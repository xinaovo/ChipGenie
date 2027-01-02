#![forbid(unsafe_code)]
//! High-contrast GPUI view for ChipGenie desktop.
//!
//! Displays a resizable left USB device tree pane and a right categorized
//! device info pane.

pub mod i18n;

rust_i18n::i18n!("locales", fallback = "en");

use std::path::PathBuf;

use chipgenie_core::{DeviceReport, FlashInfo};
use gpui::{
    div, prelude::*, px, rgb, rgba, Context, Div, ExternalPaths, FontWeight, MouseButton,
    MouseDownEvent, MouseMoveEvent, MouseUpEvent, ScrollHandle, SharedString, Stateful, Window,
};

pub use i18n::{set_active_locale, Language};

// High-contrast dark palette. No grey text is used on dark surfaces.
const COLOR_BG: u32 = 0x080B12;
const COLOR_PANEL: u32 = 0x0F1523;
const COLOR_ROW: u32 = 0x151E30;
const COLOR_ROW_HOVER: u32 = 0x1D2A44;
const COLOR_SELECTED: u32 = 0x0369A1;
const COLOR_BORDER: u32 = 0x334155;
const COLOR_SPLITTER_ACTIVE: u32 = 0x7DD3FC;
const COLOR_BTN: u32 = 0x0284C7;
const COLOR_BTN_HOVER: u32 = 0x0369A1;
const COLOR_BTN_DISABLED_BG: u32 = 0x1E293B;
const COLOR_BTN_DISABLED_BORDER: u32 = 0x475569;
const COLOR_BTN_DISABLED_TEXT: u32 = 0x94A3B8;
const COLOR_MODAL_BACKDROP: u32 = 0x04070DE0;
const COLOR_TEXT: u32 = 0xFFFFFF;
const COLOR_LABEL: u32 = 0x7DD3FC;
const COLOR_ACCENT_MSC: u32 = 0x4ADE80;
const COLOR_WARNING: u32 = 0xFDE047;
const COLOR_ERROR: u32 = 0xFCA5A5;
const COLOR_SCROLL_TRACK: u32 = 0x151E30;
const COLOR_SCROLL_THUMB: u32 = 0x7DD3FC;

pub const DEFAULT_TREE_WIDTH: f32 = 340.0;
pub const MIN_TREE_WIDTH: f32 = 220.0;
pub const MAX_TREE_WIDTH: f32 = 640.0;
const MIN_INFO_WIDTH: f32 = 280.0;
const SPLITTER_WIDTH: f32 = 6.0;
const SCROLLBAR_WIDTH: f32 = 10.0;
const MIN_THUMB_HEIGHT: f32 = 28.0;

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

/// A single key/value row rendered inside a device info category.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct InfoRow {
    pub label: String,
    pub value: String,
    pub tone: InfoTone,
}

/// A named category card in the device info pane.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct InfoSection {
    pub title: String,
    pub rows: Vec<InfoRow>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum InfoTone {
    Normal,
    Highlight,
    Warning,
    Error,
}

fn format_speed_display(speed: &str) -> String {
    match speed.trim() {
        "Low Speed" => "Low Speed (1.5 Mbps)".to_string(),
        "Full Speed" => "Full Speed (12 Mbps)".to_string(),
        "High Speed" => "High Speed (480 Mbps)".to_string(),
        "SuperSpeed" => "SuperSpeed (5 Gbps)".to_string(),
        "SuperSpeedPlus" => "SuperSpeedPlus (10 Gbps)".to_string(),
        other => other.to_string(),
    }
}

fn push_non_empty(rows: &mut Vec<InfoRow>, label: impl Into<String>, value: String, tone: InfoTone) {
    if !value.trim().is_empty() {
        rows.push(InfoRow {
            label: label.into(),
            value,
            tone,
        });
    }
}

fn format_flash_part_number(vendor: &str, part: Option<&str>) -> String {
    match part.map(str::trim).filter(|s| !s.is_empty()) {
        Some(p) if !vendor.trim().is_empty() => format!("{} {p}", vendor.trim()),
        Some(p) => p.to_string(),
        None => vendor.trim().to_string(),
    }
}

fn format_flash_configuration(
    ce_label: &str,
    kind: Option<&str>,
    page_size: Option<&str>,
) -> String {
    let base = ce_label.trim();
    let tech = match (
        kind.map(str::trim).filter(|s| !s.is_empty()),
        page_size.map(str::trim).filter(|s| !s.is_empty()),
    ) {
        (Some(k), Some(p)) => Some(format!("[{k}-{p}]")),
        (Some(k), None) => Some(format!("[{k}]")),
        (None, Some(p)) => Some(format!("[{p}]")),
        (None, None) => None,
    };
    match (base.is_empty(), tech) {
        (false, Some(t)) => format!("{base} {t}"),
        (false, None) => base.to_string(),
        (true, Some(t)) => t,
        (true, None) => String::new(),
    }
}

fn build_flash_section(flash: &FlashInfo, title: String, lang: Language) -> InfoSection {
    let mut rows = Vec::new();
    let part = format_flash_part_number(&flash.vendor, flash.part_number.as_deref());
    push_non_empty(&mut rows, lang.flash_part_number(), part, InfoTone::Highlight);
    push_non_empty(&mut rows, lang.flash_id(), flash.flash_id.clone(), InfoTone::Highlight);
    let config = format_flash_configuration(
        &flash.ce_label,
        flash.kind.as_deref(),
        flash.page_size.as_deref(),
    );
    push_non_empty(&mut rows, lang.flash_configuration(), config, InfoTone::Normal);
    if let Some(ref cap) = flash.capacity {
        push_non_empty(&mut rows, lang.flash_capacity(), cap.clone(), InfoTone::Highlight);
    } else {
        push_non_empty(
            &mut rows,
            lang.flash_capacity(),
            lang.unknown().to_string(),
            InfoTone::Warning,
        );
    }
    InfoSection { title, rows }
}

/// Convert a [`DeviceReport`] into localized, categorized sections.
///
/// Flash entries are split into `Flash Part Number`, `Flash ID`,
/// `Flash Configuration` (without capacity), and `Flash Capacity` (NAND-derived
/// only).
pub fn build_report_sections(report: &DeviceReport, lang: Language) -> Vec<InfoSection> {
    let mut sections = Vec::new();

    // 1. Device
    let mut device_rows = Vec::new();
    push_non_empty(&mut device_rows, lang.description(), report.description.clone(), InfoTone::Normal);
    push_non_empty(&mut device_rows, lang.device_type(), report.device_type.clone(), InfoTone::Normal);
    push_non_empty(
        &mut device_rows,
        lang.usb_version(),
        format!("USB {}", report.protocol_version),
        InfoTone::Normal,
    );
    push_non_empty(
        &mut device_rows,
        lang.speed(),
        format_speed_display(&report.speed),
        InfoTone::Normal,
    );
    if let Some(ma) = report.max_current_ma {
        push_non_empty(&mut device_rows, lang.max_current(), format!("{ma} mA"), InfoTone::Normal);
    }
    push_non_empty(
        &mut device_rows,
        lang.usb_device_id(),
        format!("VID = {} PID = {}", report.vendor_id, report.product_id),
        InfoTone::Highlight,
    );
    push_non_empty(&mut device_rows, lang.serial_number(), report.serial_number.clone(), InfoTone::Normal);
    push_non_empty(&mut device_rows, lang.device_vendor(), report.device_vendor.clone(), InfoTone::Normal);
    push_non_empty(&mut device_rows, lang.device_name(), report.device_name.clone(), InfoTone::Normal);
    push_non_empty(&mut device_rows, lang.device_revision(), report.device_revision.clone(), InfoTone::Normal);
    if !device_rows.is_empty() {
        sections.push(InfoSection {
            title: lang.cat_device().to_string(),
            rows: device_rows,
        });
    }

    // 2. SCSI Inquiry
    let mut scsi_rows = Vec::new();
    if let Some(ref v) = report.manufacturer {
        push_non_empty(&mut scsi_rows, lang.manufacturer(), v.clone(), InfoTone::Normal);
    }
    if let Some(ref v) = report.product_model {
        push_non_empty(&mut scsi_rows, lang.product_model(), v.clone(), InfoTone::Normal);
    }
    if let Some(ref v) = report.product_revision {
        push_non_empty(&mut scsi_rows, lang.product_revision(), v.clone(), InfoTone::Normal);
    }
    if let Some(ref reported) = report.reported_capacity {
        push_non_empty(
            &mut scsi_rows,
            lang.reported_capacity_scsi(),
            reported.clone(),
            InfoTone::Warning,
        );
    }
    if !scsi_rows.is_empty() {
        sections.push(InfoSection {
            title: lang.cat_scsi().to_string(),
            rows: scsi_rows,
        });
    }

    // 3. Controller
    let mut ctrl_rows = Vec::new();
    if let Some(ref v) = report.controller_vendor {
        push_non_empty(&mut ctrl_rows, lang.controller_vendor(), v.clone(), InfoTone::Highlight);
    }
    if let Some(ref v) = report.controller_part_number {
        push_non_empty(&mut ctrl_rows, lang.controller_part_number(), v.clone(), InfoTone::Highlight);
    } else if let Some(ref v) = report.controller_part {
        push_non_empty(&mut ctrl_rows, lang.controller_part_number(), v.clone(), InfoTone::Highlight);
    }
    if let Some(ref v) = report.firmware {
        push_non_empty(&mut ctrl_rows, lang.firmware(), v.clone(), InfoTone::Normal);
    }
    if !ctrl_rows.is_empty() {
        sections.push(InfoSection {
            title: lang.cat_controller().to_string(),
            rows: ctrl_rows,
        });
    }

    // 4. Flash (split fields, one category per chip)
    if !report.flashes.is_empty() {
        let multi = report.flashes.len() > 1;
        for (idx, flash) in report.flashes.iter().enumerate() {
            let title = lang.cat_flash(if multi { Some(idx + 1) } else { None });
            sections.push(build_flash_section(flash, title, lang));
        }
    } else if report.flash_id.is_some()
        || report.flash_vendor.is_some()
        || report.flash_part_number.is_some()
        || report.flash_ce_label.is_some()
        || report.flash_capacity.is_some()
    {
        let mut flash_rows = Vec::new();
        let part = format_flash_part_number(
            report.flash_vendor.as_deref().unwrap_or(""),
            report.flash_part_number.as_deref(),
        );
        push_non_empty(&mut flash_rows, lang.flash_part_number(), part, InfoTone::Highlight);
        if let Some(ref id) = report.flash_id {
            push_non_empty(&mut flash_rows, lang.flash_id(), id.clone(), InfoTone::Highlight);
        }
        let config = format_flash_configuration(
            report.flash_ce_label.as_deref().unwrap_or(""),
            report.flash_kind.as_deref(),
            report.flash_page_size.as_deref(),
        );
        push_non_empty(&mut flash_rows, lang.flash_configuration(), config, InfoTone::Normal);
        if let Some(ref cap) = report.flash_capacity {
            push_non_empty(&mut flash_rows, lang.flash_capacity(), cap.clone(), InfoTone::Highlight);
        }
        if !flash_rows.is_empty() {
            sections.push(InfoSection {
                title: lang.cat_flash(None),
                rows: flash_rows,
            });
        }
    }

    // 5. Diagnostics
    let mut diag_rows = Vec::new();
    if chipgenie_core::needs_firstchip_u3_replug_note(report) {
        push_non_empty(
            &mut diag_rows,
            lang.notice(),
            lang.firstchip_u3_replug_note().to_string(),
            InfoTone::Warning,
        );
    }
    if let Some(ref err) = report.vendor_probe_error {
        push_non_empty(&mut diag_rows, lang.vendor_probe_error(), err.clone(), InfoTone::Error);
    }
    if let Some(ref err) = report.scsi_error {
        push_non_empty(&mut diag_rows, lang.scsi_error(), err.clone(), InfoTone::Error);
    }
    if !diag_rows.is_empty() {
        sections.push(InfoSection {
            title: lang.cat_diagnostics().to_string(),
            rows: diag_rows,
        });
    }

    sections
}

/// Flatten [`build_report_sections`] into rows (convenience helper for tests).
pub fn build_report_rows(report: &DeviceReport, lang: Language) -> Vec<InfoRow> {
    build_report_sections(report, lang)
        .into_iter()
        .flat_map(|s| s.rows)
        .collect()
}

pub type SelectCallback =
    Box<dyn Fn(String, &mut ChipGenieView, &mut Window, &mut Context<ChipGenieView>)>;
pub type ActionCallback =
    Box<dyn Fn(&mut ChipGenieView, &mut Window, &mut Context<ChipGenieView>)>;
pub type LanguageCallback =
    Box<dyn Fn(Language, &mut ChipGenieView, &mut Window, &mut Context<ChipGenieView>)>;
pub type BoolCallback =
    Box<dyn Fn(bool, &mut ChipGenieView, &mut Window, &mut Context<ChipGenieView>)>;
pub type FloatCallback =
    Box<dyn Fn(f32, &mut ChipGenieView, &mut Window, &mut Context<ChipGenieView>)>;
pub type PathCallback =
    Box<dyn Fn(PathBuf, &mut ChipGenieView, &mut Window, &mut Context<ChipGenieView>)>;

/// Clamp the tree pane width against the configured bounds and viewport size.
pub fn clamp_tree_width(width: f32, viewport_width: f32) -> f32 {
    let dynamic_max = if viewport_width > 0.0 {
        (viewport_width - MIN_INFO_WIDTH - SPLITTER_WIDTH).clamp(MIN_TREE_WIDTH, MAX_TREE_WIDTH)
    } else {
        MAX_TREE_WIDTH
    };
    width.clamp(MIN_TREE_WIDTH, dynamic_max)
}

#[derive(Clone, Copy)]
struct DragResize {
    start_x: f32,
    start_width: f32,
}

#[derive(Clone, Copy)]
struct DragScrollbar {
    start_y: f32,
    start_offset_y: f32,
    max_offset_y: f32,
    track_height: f32,
    thumb_height: f32,
}

/// Build and host metadata displayed in the Version Information modal.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct VersionInfo {
    pub version: String,
    pub commit: String,
    pub target: String,
    pub profile: String,
    pub rustc: String,
    pub os_info: String,
}

/// ChipGenie GPUI view for the desktop frontend.
pub struct ChipGenieView {
    version: String,
    version_info: VersionInfo,
    show_version_modal: bool,
    show_eula_readonly: bool,
    language: Language,
    system_language: Language,
    lang_menu_open: bool,
    auto_refresh: bool,
    tree_width: f32,
    resizing_tree: Option<DragResize>,
    dragging_info_scroll: Option<DragScrollbar>,
    info_scroll_handle: ScrollHandle,
    tree_scroll_handle: ScrollHandle,
    needs_scrollbar_refresh: bool,
    last_viewport: (f32, f32),
    nodes: Vec<UsbTreeNode>,
    selected_id: Option<String>,
    status: ProbeStatus,
    notice: Option<String>,
    toast: Option<(u64, String)>,
    next_toast_id: u64,
    eula_required: bool,
    eula_scroll_handle: ScrollHandle,
    chipgenie_db_error: Option<String>,
    app_dir_hint: String,
    needs_chips_db: bool,
    db_setup_busy: bool,
    db_setup_error: Option<String>,
    on_select: Option<SelectCallback>,
    on_refresh: Option<ActionCallback>,
    on_language_change: Option<LanguageCallback>,
    on_auto_refresh_change: Option<BoolCallback>,
    on_tree_width_change: Option<FloatCallback>,
    on_select_wdb: Option<ActionCallback>,
    on_drop_wdb: Option<PathCallback>,
    on_retry_chipgenie_db: Option<ActionCallback>,
    on_accept_eula: Option<ActionCallback>,
    on_quit: Option<ActionCallback>,
}

impl Default for ChipGenieView {
    fn default() -> Self {
        Self::new()
    }
}

impl ChipGenieView {
    /// Create a new desktop view.
    pub fn new() -> Self {
        Self {
            version: env!("CARGO_PKG_VERSION").to_string(),
            version_info: VersionInfo {
                version: env!("CARGO_PKG_VERSION").to_string(),
                ..Default::default()
            },
            show_version_modal: false,
            show_eula_readonly: false,
            language: Language::En,
            system_language: Language::En,
            lang_menu_open: false,
            auto_refresh: true,
            tree_width: DEFAULT_TREE_WIDTH,
            resizing_tree: None,
            dragging_info_scroll: None,
            info_scroll_handle: ScrollHandle::new(),
            tree_scroll_handle: ScrollHandle::new(),
            needs_scrollbar_refresh: false,
            last_viewport: (0.0, 0.0),
            nodes: Vec::new(),
            selected_id: None,
            status: ProbeStatus::Idle,
            notice: None,
            toast: None,
            next_toast_id: 0,
            eula_required: false,
            eula_scroll_handle: ScrollHandle::new(),
            chipgenie_db_error: None,
            app_dir_hint: String::new(),
            needs_chips_db: false,
            db_setup_busy: false,
            db_setup_error: None,
            on_select: None,
            on_refresh: None,
            on_language_change: None,
            on_auto_refresh_change: None,
            on_tree_width_change: None,
            on_select_wdb: None,
            on_drop_wdb: None,
            on_retry_chipgenie_db: None,
            on_accept_eula: None,
            on_quit: None,
        }
    }

    pub fn set_version(&mut self, version: impl Into<String>) {
        let v = version.into();
        self.version = v.clone();
        self.version_info.version = v;
    }

    pub fn set_version_info(&mut self, info: VersionInfo) {
        self.version = info.version.clone();
        self.version_info = info;
    }

    pub fn set_initial_language(&mut self, lang: Language) {
        self.language = lang;
    }

    pub fn set_system_language(&mut self, lang: Language) {
        self.system_language = lang;
    }

    pub fn language(&self) -> Language {
        self.language
    }

    pub fn set_initial_auto_refresh(&mut self, enabled: bool) {
        self.auto_refresh = enabled;
    }

    pub fn auto_refresh(&self) -> bool {
        self.auto_refresh
    }

    pub fn set_initial_tree_width(&mut self, width: f32) {
        self.tree_width = width.clamp(MIN_TREE_WIDTH, MAX_TREE_WIDTH);
    }

    pub fn tree_width(&self) -> f32 {
        self.tree_width
    }

    pub fn set_on_select(&mut self, callback: SelectCallback) {
        self.on_select = Some(callback);
    }

    pub fn set_on_refresh(&mut self, callback: ActionCallback) {
        self.on_refresh = Some(callback);
    }

    pub fn set_on_language_change(&mut self, callback: LanguageCallback) {
        self.on_language_change = Some(callback);
    }

    pub fn set_on_auto_refresh_change(&mut self, callback: BoolCallback) {
        self.on_auto_refresh_change = Some(callback);
    }

    pub fn set_on_tree_width_change(&mut self, callback: FloatCallback) {
        self.on_tree_width_change = Some(callback);
    }

    pub fn set_on_select_wdb(&mut self, callback: ActionCallback) {
        self.on_select_wdb = Some(callback);
    }

    pub fn set_on_drop_wdb(&mut self, callback: PathCallback) {
        self.on_drop_wdb = Some(callback);
    }

    pub fn set_on_retry_chipgenie_db(&mut self, callback: ActionCallback) {
        self.on_retry_chipgenie_db = Some(callback);
    }

    pub fn set_on_quit(&mut self, callback: ActionCallback) {
        self.on_quit = Some(callback);
    }

    pub fn set_on_accept_eula(&mut self, callback: ActionCallback) {
        self.on_accept_eula = Some(callback);
    }

    pub fn eula_required(&self) -> bool {
        self.eula_required
    }

    pub fn set_eula_required(&mut self, required: bool, cx: &mut Context<Self>) {
        self.eula_required = required;
        self.needs_scrollbar_refresh = true;
        cx.notify();
    }

    pub fn set_app_dir_hint(&mut self, dir: impl Into<String>) {
        self.app_dir_hint = dir.into();
    }

    pub fn chipgenie_db_error(&self) -> Option<&str> {
        self.chipgenie_db_error.as_deref()
    }

    pub fn set_chipgenie_db_error(&mut self, error: Option<String>, cx: &mut Context<Self>) {
        self.chipgenie_db_error = error;
        self.needs_scrollbar_refresh = true;
        cx.notify();
    }

    pub fn needs_chips_db(&self) -> bool {
        self.needs_chips_db
    }

    pub fn set_db_setup_state(
        &mut self,
        needs_chips_db: bool,
        busy: bool,
        error: Option<String>,
        cx: &mut Context<Self>,
    ) {
        self.needs_chips_db = needs_chips_db;
        self.db_setup_busy = busy;
        self.db_setup_error = error;
        self.needs_scrollbar_refresh = true;
        cx.notify();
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
        self.info_scroll_handle.set_offset(gpui::point(px(0.0), px(0.0)));
        self.needs_scrollbar_refresh = true;
        cx.notify();
    }

    pub fn set_notice(&mut self, notice: Option<String>, cx: &mut Context<Self>) {
        self.notice = notice;
        self.needs_scrollbar_refresh = true;
        cx.notify();
    }

    /// Show a dismissible toast notification and return its unique ID.
    pub fn show_toast(&mut self, message: impl Into<String>, cx: &mut Context<Self>) -> u64 {
        self.next_toast_id = self.next_toast_id.wrapping_add(1);
        let id = self.next_toast_id;
        self.toast = Some((id, message.into()));
        cx.notify();
        id
    }

    /// Dismiss the active toast. When `id` is `Some`, only dismisses if it
    /// matches the currently displayed toast so stale timers are ignored.
    pub fn dismiss_toast(&mut self, id: Option<u64>, cx: &mut Context<Self>) {
        let should_clear = match (&self.toast, id) {
            (Some(_), None) => true,
            (Some((active_id, _)), Some(target)) => *active_id == target,
            (None, _) => false,
        };
        if should_clear {
            self.toast = None;
            cx.notify();
        }
    }

    pub fn toast_message(&self) -> Option<&str> {
        self.toast.as_ref().map(|(_, msg)| msg.as_str())
    }

    fn render_button(
        &self,
        id: &'static str,
        label: impl Into<SharedString>,
        disabled: bool,
        on_click: impl Fn(&mut Self, &mut Window, &mut Context<Self>) + 'static,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let base = div()
            .id(id)
            .flex_shrink_0()
            .px(px(10.0))
            .py(px(5.0))
            .rounded(px(4.0))
            .text_size(px(12.0))
            .font_weight(FontWeight::SEMIBOLD)
            .child(label.into());

        if disabled {
            base.bg(rgb(COLOR_BTN_DISABLED_BG))
                .border_1()
                .border_color(rgb(COLOR_BTN_DISABLED_BORDER))
                .text_color(rgb(COLOR_BTN_DISABLED_TEXT))
        } else {
            base.bg(rgb(COLOR_BTN))
                .hover(|style| style.bg(rgb(COLOR_BTN_HOVER)))
                .cursor_pointer()
                .text_color(rgb(COLOR_TEXT))
                .on_click(cx.listener(move |this, _event, window, cx| {
                    on_click(this, window, cx);
                }))
        }
    }

    fn render_auto_refresh_checkbox(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let checked = self.auto_refresh;
        let box_el = div()
            .w(px(15.0))
            .h(px(15.0))
            .flex_shrink_0()
            .flex()
            .items_center()
            .justify_center()
            .rounded(px(3.0))
            .border_1()
            .border_color(rgb(if checked { COLOR_LABEL } else { COLOR_TEXT }))
            .bg(rgb(if checked { COLOR_BTN } else { COLOR_ROW }))
            .text_size(px(11.0))
            .font_weight(FontWeight::BOLD)
            .text_color(rgb(COLOR_TEXT))
            .child(if checked { "✓" } else { "" });

        div()
            .id("auto-refresh-checkbox")
            .flex_shrink_0()
            .flex()
            .flex_row()
            .items_center()
            .gap(px(5.0))
            .px(px(6.0))
            .py(px(4.0))
            .rounded(px(4.0))
            .hover(|style| style.bg(rgb(COLOR_ROW_HOVER)))
            .cursor_pointer()
            .child(box_el)
            .child(
                div()
                    .text_size(px(12.0))
                    .text_color(rgb(COLOR_TEXT))
                    .child(self.language.auto_refresh()),
            )
            .on_click(cx.listener(|this, _event, window, cx| {
                let next = !this.auto_refresh;
                this.auto_refresh = next;
                if let Some(cb) = this.on_auto_refresh_change.take() {
                    cb(next, this, window, cx);
                    this.on_auto_refresh_change = Some(cb);
                }
                cx.notify();
            }))
    }

    fn render_footer(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let lang = self.language;
        let arrow = if self.lang_menu_open { "▲" } else { "▼" };

        let mut lang_control = div()
            .relative()
            .flex_shrink_0()
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|_this, _event: &MouseDownEvent, _window, cx| {
                    cx.stop_propagation();
                }),
            )
            .child(
            div()
                .id("lang-dropdown-btn")
                .flex()
                .flex_row()
                .items_center()
                .gap(px(6.0))
                .px(px(8.0))
                .py(px(4.0))
                .rounded(px(4.0))
                .bg(rgb(COLOR_ROW))
                .border_1()
                .border_color(rgb(if self.lang_menu_open {
                    COLOR_LABEL
                } else {
                    COLOR_BORDER
                }))
                .hover(|style| style.bg(rgb(COLOR_ROW_HOVER)))
                .cursor_pointer()
                .text_size(px(12.0))
                .text_color(rgb(COLOR_TEXT))
                .child(lang.display_name())
                .child(
                    div()
                        .text_size(px(9.0))
                        .text_color(rgb(COLOR_LABEL))
                        .child(arrow),
                )
                .on_click(cx.listener(|this, _event, _window, cx| {
                    this.lang_menu_open = !this.lang_menu_open;
                    cx.notify();
                })),
        );

        if self.lang_menu_open {
            let mut menu = div()
                .absolute()
                .bottom(px(30.0))
                .left(px(0.0))
                .min_w(px(110.0))
                .flex()
                .flex_col()
                .p(px(4.0))
                .gap(px(2.0))
                .rounded(px(4.0))
                .bg(rgb(COLOR_ROW))
                .border_1()
                .border_color(rgb(COLOR_LABEL))
                .on_mouse_down(
                    MouseButton::Left,
                    cx.listener(|_this, _event: &MouseDownEvent, _window, cx| {
                        cx.stop_propagation();
                    }),
                );

            for opt in Language::ordered_for_system(self.system_language) {
                let selected = opt == self.language;
                menu = menu.child(
                    div()
                        .id(SharedString::from(format!("lang-opt-{}", opt.code())))
                        .w_full()
                        .px(px(8.0))
                        .py(px(5.0))
                        .rounded(px(3.0))
                        .bg(rgb(if selected { COLOR_SELECTED } else { COLOR_ROW }))
                        .hover(|style| {
                            style.bg(rgb(if selected {
                                COLOR_SELECTED
                            } else {
                                COLOR_ROW_HOVER
                            }))
                        })
                        .cursor_pointer()
                        .text_size(px(12.0))
                        .font_weight(if selected {
                            FontWeight::SEMIBOLD
                        } else {
                            FontWeight::NORMAL
                        })
                        .text_color(rgb(COLOR_TEXT))
                        .child(opt.display_name())
                        .on_click(cx.listener(move |this, _event, window, cx| {
                            this.lang_menu_open = false;
                            if this.language != opt {
                                this.language = opt;
                                set_active_locale(opt);
                                this.needs_scrollbar_refresh = true;
                                if let Some(cb) = this.on_language_change.take() {
                                    cb(opt, this, window, cx);
                                    this.on_language_change = Some(cb);
                                }
                            }
                            cx.notify();
                        })),
                );
            }
            lang_control = lang_control.child(menu);
        }

        div()
            .flex_shrink_0()
            .flex()
            .flex_row()
            .items_center()
            .justify_between()
            .gap(px(8.0))
            .px(px(10.0))
            .py(px(7.0))
            .border_t_1()
            .border_color(rgb(COLOR_BORDER))
            .bg(rgb(COLOR_PANEL))
            .child(lang_control)
            .child(
                div()
                    .id("version-info-btn")
                    .flex_shrink_0()
                    .px(px(8.0))
                    .py(px(3.0))
                    .rounded(px(4.0))
                    .bg(rgb(COLOR_ROW))
                    .border_1()
                    .border_color(rgb(COLOR_BORDER))
                    .text_size(px(12.0))
                    .font_weight(FontWeight::MEDIUM)
                    .text_color(rgb(COLOR_BTN_DISABLED_TEXT))
                    .hover(|style| {
                        style
                            .bg(rgb(COLOR_ROW_HOVER))
                            .border_color(rgb(COLOR_LABEL))
                            .text_color(rgb(COLOR_TEXT))
                    })
                    .cursor_pointer()
                    .child(SharedString::from(format!("v{}", self.version)))
                    .on_click(cx.listener(|this, _event, _window, cx| {
                        this.lang_menu_open = false;
                        this.show_version_modal = true;
                        cx.notify();
                    })),
            )
    }

    fn render_tree_pane(&self, effective_width: f32, cx: &mut Context<Self>) -> impl IntoElement {
        let lang = self.language;
        let header = div()
            .flex_shrink_0()
            .flex()
            .flex_row()
            .flex_wrap()
            .items_center()
            .justify_between()
            .gap(px(6.0))
            .px(px(10.0))
            .py(px(8.0))
            .border_b_1()
            .border_color(rgb(COLOR_BORDER))
            .child(
                div()
                    .text_size(px(13.0))
                    .font_weight(FontWeight::BOLD)
                    .text_color(rgb(COLOR_TEXT))
                    .child(lang.usb_devices()),
            )
            .child(
                div()
                    .flex()
                    .flex_row()
                    .items_center()
                    .gap(px(6.0))
                    .child(self.render_auto_refresh_checkbox(cx))
                    .child(self.render_button(
                        "refresh-btn",
                        lang.refresh(),
                        self.auto_refresh,
                        |this, window, cx| {
                            if let Some(cb) = this.on_refresh.take() {
                                cb(this, window, cx);
                                this.on_refresh = Some(cb);
                            }
                        },
                        cx,
                    )),
            );

        let mut list_content = div()
            .w_full()
            .min_w(px(0.0))
            .flex_shrink_0()
            .flex()
            .flex_col()
            .p(px(6.0))
            .gap(px(2.0));

        if self.nodes.is_empty() {
            list_content = list_content.child(
                div()
                    .flex_shrink_0()
                    .px(px(8.0))
                    .py(px(8.0))
                    .text_size(px(13.0))
                    .text_color(rgb(COLOR_TEXT))
                    .child(lang.no_usb_devices()),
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
                    .min_w(px(0.0))
                    .flex_shrink_0()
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
                            this.lang_menu_open = false;
                            this.selected_id = Some(node_id.clone());
                            if let Some(cb) = this.on_select.take() {
                                cb(node_id.clone(), this, window, cx);
                                this.on_select = Some(cb);
                            }
                            cx.notify();
                        }));
                }

                list_content = list_content.child(row);
            }
        }

        let list = div()
            .id("usb-tree-scroll")
            .track_scroll(&self.tree_scroll_handle)
            .flex_1()
            .min_h(px(0.0))
            .w_full()
            .overflow_y_scroll()
            .child(list_content);

        div()
            .w(px(effective_width))
            .min_w(px(MIN_TREE_WIDTH))
            .h_full()
            .min_h(px(0.0))
            .flex_shrink_0()
            .flex()
            .flex_col()
            .bg(rgb(COLOR_PANEL))
            .child(header)
            .child(list)
            .child(self.render_footer(cx))
    }

    fn render_splitter(&self, effective_width: f32, cx: &mut Context<Self>) -> impl IntoElement {
        let active = self.resizing_tree.is_some();
        div()
            .id("tree-splitter")
            .w(px(SPLITTER_WIDTH))
            .h_full()
            .flex_shrink_0()
            .flex()
            .items_center()
            .justify_center()
            .bg(rgb(COLOR_PANEL))
            .hover(|style| style.bg(rgb(COLOR_ROW_HOVER)))
            .child(
                div()
                    .w(px(if active { 2.0 } else { 1.0 }))
                    .h_full()
                    .bg(rgb(if active {
                        COLOR_SPLITTER_ACTIVE
                    } else {
                        COLOR_BORDER
                    })),
            )
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(move |this, event: &MouseDownEvent, _window, cx| {
                    this.lang_menu_open = false;
                    this.resizing_tree = Some(DragResize {
                        start_x: f32::from(event.position.x),
                        start_width: effective_width,
                    });
                    cx.notify();
                }),
            )
    }

    fn render_info_scrollbar(&self, cx: &mut Context<Self>) -> Option<impl IntoElement> {
        let max_offset_y = f32::from(self.info_scroll_handle.max_offset().y);
        if max_offset_y <= 1.0 {
            return None;
        }
        let track_height = f32::from(self.info_scroll_handle.bounds().size.height);
        if track_height <= 1.0 {
            return None;
        }
        let current_offset_y = (-f32::from(self.info_scroll_handle.offset().y)).clamp(0.0, max_offset_y);
        let content_height = track_height + max_offset_y;
        let thumb_height =
            ((track_height / content_height) * track_height).clamp(MIN_THUMB_HEIGHT, track_height);
        let usable_track = (track_height - thumb_height).max(0.0);
        let thumb_top = if max_offset_y > 0.0 {
            (current_offset_y / max_offset_y) * usable_track
        } else {
            0.0
        };

        Some(
            div()
                .id("info-scrollbar-track")
                .w(px(SCROLLBAR_WIDTH))
                .h_full()
                .flex_shrink_0()
                .relative()
                .bg(rgb(COLOR_SCROLL_TRACK))
                .border_l_1()
                .border_color(rgb(COLOR_BORDER))
                .child(
                    div()
                        .id("info-scrollbar-thumb")
                        .absolute()
                        .left(px(1.0))
                        .right(px(1.0))
                        .top(px(thumb_top))
                        .h(px(thumb_height))
                        .rounded(px(4.0))
                        .bg(rgb(COLOR_SCROLL_THUMB))
                        .cursor_pointer()
                        .on_mouse_down(
                            MouseButton::Left,
                            cx.listener(move |this, event: &MouseDownEvent, _window, _cx| {
                                this.dragging_info_scroll = Some(DragScrollbar {
                                    start_y: f32::from(event.position.y),
                                    start_offset_y: current_offset_y,
                                    max_offset_y,
                                    track_height,
                                    thumb_height,
                                });
                            }),
                        ),
                ),
        )
    }

    fn render_info_pane(&self, viewport_w: f32, cx: &mut Context<Self>) -> impl IntoElement {
        let lang = self.language;
        let compact = viewport_w > 0.0 && viewport_w < 760.0;

        let header = div()
            .flex_shrink_0()
            .flex()
            .flex_row()
            .items_center()
            .justify_between()
            .gap(px(8.0))
            .px(px(14.0))
            .py(px(8.0))
            .border_b_1()
            .border_color(rgb(COLOR_BORDER))
            .child(
                div()
                    .text_size(px(13.0))
                    .font_weight(FontWeight::BOLD)
                    .text_color(rgb(COLOR_TEXT))
                    .child(lang.device_info()),
            );

        let mut content = div()
            .w_full()
            .min_w(px(0.0))
            .flex_shrink_0()
            .flex()
            .flex_col()
            .p(px(12.0))
            .gap(px(10.0));

        if let Some(ref notice) = self.notice {
            content = content.child(
                div()
                    .w_full()
                    .min_w(px(0.0))
                    .flex_shrink_0()
                    .px(px(12.0))
                    .py(px(8.0))
                    .rounded(px(4.0))
                    .border_1()
                    .border_color(rgb(COLOR_WARNING))
                    .bg(rgb(COLOR_ROW))
                    .text_size(px(12.0))
                    .text_color(rgb(COLOR_WARNING))
                    .child(SharedString::from(notice.clone())),
            );
        }

        match &self.status {
            ProbeStatus::Idle => {
                content = content.child(
                    div()
                        .flex_shrink_0()
                        .text_size(px(13.0))
                        .text_color(rgb(COLOR_TEXT))
                        .child(lang.prompt_select_tree()),
                );
            }
            ProbeStatus::Probing(label) => {
                content = content.child(
                    div()
                        .flex_shrink_0()
                        .text_size(px(13.0))
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(rgb(COLOR_LABEL))
                        .child(SharedString::from(lang.probing(label))),
                );
            }
            ProbeStatus::Error(err) => {
                content = content.child(
                    div()
                        .w_full()
                        .min_w(px(0.0))
                        .flex_shrink_0()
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
                let sections = build_report_sections(report, lang);
                for section in sections {
                    let mut card = div()
                        .w_full()
                        .min_w(px(0.0))
                        .flex_shrink_0()
                        .flex()
                        .flex_col()
                        .rounded(px(6.0))
                        .bg(rgb(COLOR_PANEL))
                        .border_1()
                        .border_color(rgb(COLOR_BORDER))
                        .overflow_hidden();

                    card = card.child(
                        div()
                            .w_full()
                            .flex_shrink_0()
                            .px(px(12.0))
                            .py(px(6.0))
                            .bg(rgb(COLOR_ROW))
                            .border_b_1()
                            .border_color(rgb(COLOR_BORDER))
                            .text_size(px(12.0))
                            .font_weight(FontWeight::BOLD)
                            .text_color(rgb(COLOR_LABEL))
                            .child(SharedString::from(section.title)),
                    );

                    for (idx, row) in section.rows.into_iter().enumerate() {
                        let value_color = match row.tone {
                            InfoTone::Normal => COLOR_TEXT,
                            InfoTone::Highlight => COLOR_ACCENT_MSC,
                            InfoTone::Warning => COLOR_WARNING,
                            InfoTone::Error => COLOR_ERROR,
                        };
                        let mut row_el = div()
                            .w_full()
                            .min_w(px(0.0))
                            .flex_shrink_0()
                            .flex()
                            .px(px(12.0))
                            .py(px(6.0))
                            .gap(px(if compact { 2.0 } else { 12.0 }));
                        if idx > 0 {
                            row_el = row_el.border_t_1().border_color(rgb(COLOR_BORDER));
                        }
                        if compact {
                            row_el = row_el.flex_col().child(
                                div()
                                    .w_full()
                                    .text_size(px(11.0))
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .text_color(rgb(COLOR_LABEL))
                                    .child(SharedString::from(row.label)),
                            );
                        } else {
                            row_el = row_el.flex_row().items_start().child(
                                div()
                                    .w(px(190.0))
                                    .flex_shrink_0()
                                    .text_size(px(12.0))
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .text_color(rgb(COLOR_LABEL))
                                    .child(SharedString::from(row.label)),
                            );
                        }
                        row_el = row_el.child(
                            div()
                                .flex_1()
                                .min_w(px(0.0))
                                .text_size(px(12.0))
                                .text_color(rgb(value_color))
                                .child(SharedString::from(row.value)),
                        );
                        card = card.child(row_el);
                    }

                    content = content.child(card);
                }
            }
        }

        let body = div()
            .id("device-info-scroll")
            .track_scroll(&self.info_scroll_handle)
            .flex_1()
            .h_full()
            .min_h(px(0.0))
            .min_w(px(0.0))
            .overflow_y_scroll()
            .on_scroll(cx.listener(|_this, _event, _window, cx| {
                cx.notify();
            }))
            .child(content);

        let mut scroll_area = div()
            .flex_1()
            .min_h(px(0.0))
            .min_w(px(0.0))
            .w_full()
            .flex()
            .flex_row()
            .overflow_hidden()
            .child(body);

        if let Some(scrollbar) = self.render_info_scrollbar(cx) {
            scroll_area = scroll_area.child(scrollbar);
        }

        div()
            .flex_1()
            .min_w(px(0.0))
            .h_full()
            .min_h(px(0.0))
            .overflow_hidden()
            .flex()
            .flex_col()
            .bg(rgb(COLOR_BG))
            .child(header)
            .child(scroll_area)
    }

    fn render_db_setup_modal(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let lang = self.language;
        let busy = self.db_setup_busy;

        let mut card = div()
            .id("wdb-setup-card")
            .w_full()
            .max_w(px(520.0))
            .flex_shrink_0()
            .flex()
            .flex_col()
            .gap(px(12.0))
            .p(px(20.0))
            .rounded(px(8.0))
            .bg(rgb(COLOR_PANEL))
            .border_2()
            .border_color(rgb(COLOR_LABEL))
            .child(
                div()
                    .text_size(px(15.0))
                    .font_weight(FontWeight::BOLD)
                    .text_color(rgb(COLOR_LABEL))
                    .child(lang.db_missing_title()),
            )
            .child(
                div()
                    .text_size(px(13.0))
                    .text_color(rgb(COLOR_TEXT))
                    .child(lang.db_missing_body()),
            )
            .child(
                div()
                    .id("wdb-drop-zone")
                    .w_full()
                    .py(px(28.0))
                    .px(px(16.0))
                    .flex()
                    .flex_col()
                    .items_center()
                    .justify_center()
                    .gap(px(12.0))
                    .rounded(px(6.0))
                    .bg(rgb(COLOR_ROW))
                    .border_2()
                    .border_dashed()
                    .border_color(rgb(COLOR_LABEL))
                    .drag_over::<ExternalPaths>(|style, _, _, _| {
                        style
                            .bg(rgb(COLOR_ROW_HOVER))
                            .border_color(rgb(COLOR_ACCENT_MSC))
                    })
                    .on_drop::<ExternalPaths>(cx.listener(
                        |this, paths: &ExternalPaths, window, cx| {
                            if let Some(path) = paths.paths().first().cloned() {
                                if let Some(cb) = this.on_drop_wdb.take() {
                                    cb(path, this, window, cx);
                                    this.on_drop_wdb = Some(cb);
                                }
                            }
                        },
                    ))
                    .child(
                        div()
                            .text_size(px(13.0))
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(rgb(COLOR_TEXT))
                            .child(if busy {
                                lang.converting_wdb()
                            } else {
                                lang.db_drop_hint()
                            }),
                    )
                    .child(self.render_button(
                        "select-wdb-btn",
                        lang.select_wdb(),
                        busy,
                        |this, window, cx| {
                            if let Some(cb) = this.on_select_wdb.take() {
                                cb(this, window, cx);
                                this.on_select_wdb = Some(cb);
                            }
                        },
                        cx,
                    )),
            );

        if let Some(ref err) = self.db_setup_error {
            card = card.child(
                div()
                    .w_full()
                    .px(px(10.0))
                    .py(px(6.0))
                    .rounded(px(4.0))
                    .border_1()
                    .border_color(rgb(COLOR_ERROR))
                    .bg(rgb(COLOR_ROW))
                    .text_size(px(12.0))
                    .text_color(rgb(COLOR_ERROR))
                    .child(SharedString::from(err.clone())),
            );
        }

        div()
            .id("wdb-modal-backdrop")
            .absolute()
            .inset_0()
            .size_full()
            .p(px(24.0))
            .flex()
            .items_center()
            .justify_center()
            .bg(rgba(COLOR_MODAL_BACKDROP))
            .occlude()
            .on_mouse_down(MouseButton::Left, cx.listener(|_this, _event, _window, cx| {
                cx.stop_propagation();
            }))
            .on_drop::<ExternalPaths>(cx.listener(|this, paths: &ExternalPaths, window, cx| {
                if let Some(path) = paths.paths().first().cloned() {
                    if let Some(cb) = this.on_drop_wdb.take() {
                        cb(path, this, window, cx);
                        this.on_drop_wdb = Some(cb);
                    }
                }
            }))
            .child(card)
    }

    fn render_eula_modal(&self, read_only: bool, cx: &mut Context<Self>) -> impl IntoElement {
        let lang = self.language;
        let arrow = if self.lang_menu_open { "▲" } else { "▼" };

        let mut lang_control = div()
            .relative()
            .flex_shrink_0()
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|_this, _event: &MouseDownEvent, _window, cx| {
                    cx.stop_propagation();
                }),
            )
            .child(
            div()
                .id("eula-lang-dropdown-btn")
                .flex()
                .flex_row()
                .items_center()
                .gap(px(6.0))
                .px(px(8.0))
                .py(px(4.0))
                .rounded(px(4.0))
                .bg(rgb(COLOR_ROW))
                .border_1()
                .border_color(rgb(COLOR_BORDER))
                .hover(|style| style.bg(rgb(COLOR_ROW_HOVER)))
                .cursor_pointer()
                .text_size(px(12.0))
                .text_color(rgb(COLOR_TEXT))
                .child(lang.display_name())
                .child(
                    div()
                        .text_size(px(10.0))
                        .text_color(rgb(COLOR_LABEL))
                        .child(arrow),
                )
                .on_click(cx.listener(|this, _event, _window, cx| {
                    this.lang_menu_open = !this.lang_menu_open;
                    cx.notify();
                })),
        );

        if self.lang_menu_open {
            let mut menu = div()
                .absolute()
                .bottom(px(30.0))
                .left(px(0.0))
                .min_w(px(120.0))
                .flex()
                .flex_col()
                .p(px(4.0))
                .gap(px(2.0))
                .rounded(px(4.0))
                .bg(rgb(COLOR_ROW))
                .border_1()
                .border_color(rgb(COLOR_LABEL))
                .on_mouse_down(
                    MouseButton::Left,
                    cx.listener(|_this, _event: &MouseDownEvent, _window, cx| {
                        cx.stop_propagation();
                    }),
                );

            for opt in Language::ordered_for_system(self.system_language) {
                let selected = opt == self.language;
                menu = menu.child(
                    div()
                        .id(SharedString::from(format!("eula-lang-opt-{}", opt.code())))
                        .w_full()
                        .px(px(8.0))
                        .py(px(5.0))
                        .rounded(px(3.0))
                        .bg(rgb(if selected { COLOR_SELECTED } else { COLOR_ROW }))
                        .hover(|style| {
                            style.bg(rgb(if selected {
                                COLOR_SELECTED
                            } else {
                                COLOR_ROW_HOVER
                            }))
                        })
                        .cursor_pointer()
                        .text_size(px(12.0))
                        .font_weight(if selected {
                            FontWeight::SEMIBOLD
                        } else {
                            FontWeight::NORMAL
                        })
                        .text_color(rgb(COLOR_TEXT))
                        .child(opt.display_name())
                        .on_click(cx.listener(move |this, _event, window, cx| {
                            this.lang_menu_open = false;
                            if this.language != opt {
                                this.language = opt;
                                set_active_locale(opt);
                                this.needs_scrollbar_refresh = true;
                                if let Some(cb) = this.on_language_change.take() {
                                    cb(opt, this, window, cx);
                                    this.on_language_change = Some(cb);
                                }
                            }
                            cx.notify();
                        })),
                );
            }
            lang_control = lang_control.child(menu);
        }

        let mut body = div()
            .id("eula-scroll-content")
            .w_full()
            .flex_1()
            .min_h(px(0.0))
            .overflow_y_scroll()
            .track_scroll(&self.eula_scroll_handle)
            .pr(px(8.0))
            .flex()
            .flex_col()
            .gap(px(10.0))
            .child(
                div()
                    .w_full()
                    .p(px(10.0))
                    .rounded(px(6.0))
                    .bg(rgb(COLOR_ROW))
                    .border_1()
                    .border_color(rgb(COLOR_BORDER))
                    .flex()
                    .flex_col()
                    .gap(px(6.0))
                    .child(
                        div()
                            .text_size(px(13.0))
                            .font_weight(FontWeight::BOLD)
                            .text_color(rgb(COLOR_LABEL))
                            .child(SharedString::from(lang.eula_license_heading())),
                    )
                    .child(
                        div()
                            .text_size(px(12.0))
                            .text_color(rgb(COLOR_TEXT))
                            .child(SharedString::from(lang.eula_license_body())),
                    ),
            )
            .child(
                div()
                    .text_size(px(14.0))
                    .font_weight(FontWeight::BOLD)
                    .text_color(rgb(COLOR_WARNING))
                    .child(SharedString::from(lang.eula_disclaimer_heading())),
            )
            .child(
                div()
                    .w_full()
                    .p(px(10.0))
                    .rounded(px(6.0))
                    .bg(rgb(COLOR_ROW))
                    .border_1()
                    .border_color(rgb(COLOR_ERROR))
                    .text_size(px(12.0))
                    .font_weight(FontWeight::BOLD)
                    .text_color(rgb(COLOR_ERROR))
                    .child(SharedString::from(lang.eula_warning_lead())),
            );

        for p in lang.eula_intro_paragraphs() {
            body = body.child(
                div()
                    .text_size(px(12.0))
                    .text_color(rgb(COLOR_TEXT))
                    .child(SharedString::from(p)),
            );
        }

        body = body
            .child(
                div()
                    .text_size(px(13.0))
                    .font_weight(FontWeight::BOLD)
                    .text_color(rgb(COLOR_LABEL))
                    .child(SharedString::from(lang.eula_risks_heading())),
            )
            .child(
                div()
                    .text_size(px(12.0))
                    .text_color(rgb(COLOR_TEXT))
                    .child(SharedString::from(lang.eula_risks_intro())),
            );

        for item in lang.eula_risk_items() {
            body = body.child(
                div()
                    .pl(px(8.0))
                    .text_size(px(12.0))
                    .text_color(rgb(COLOR_TEXT))
                    .child(SharedString::from(item)),
            );
        }

        body = body.child(
            div()
                .text_size(px(13.0))
                .font_weight(FontWeight::BOLD)
                .text_color(rgb(COLOR_LABEL))
                .child(SharedString::from(lang.eula_before_heading())),
        );

        for item in lang.eula_before_items() {
            body = body.child(
                div()
                    .pl(px(8.0))
                    .text_size(px(12.0))
                    .text_color(rgb(COLOR_TEXT))
                    .child(SharedString::from(item)),
            );
        }

        body = body.child(
            div()
                .text_size(px(13.0))
                .font_weight(FontWeight::BOLD)
                .text_color(rgb(COLOR_LABEL))
                .child(SharedString::from(lang.eula_liability_heading())),
        );

        for p in lang.eula_liability_paragraphs() {
            body = body.child(
                div()
                    .text_size(px(12.0))
                    .text_color(rgb(COLOR_TEXT))
                    .child(SharedString::from(p)),
            );
        }

        body = body.child(
            div()
                .text_size(px(12.0))
                .font_weight(FontWeight::BOLD)
                .text_color(rgb(COLOR_WARNING))
                .child(SharedString::from(lang.eula_closing())),
        );

        let eula_buttons = if read_only {
            div().flex().flex_row().gap(px(10.0)).child(self.render_button(
                "eula-ok-btn",
                lang.about_ok(),
                false,
                |this, _window, cx| {
                    this.show_eula_readonly = false;
                    this.lang_menu_open = false;
                    cx.notify();
                },
                cx,
            ))
        } else {
            div()
                .flex()
                .flex_row()
                .gap(px(10.0))
                .child(self.render_button(
                    "eula-decline-btn",
                    lang.eula_decline(),
                    false,
                    |this, window, cx| {
                        if let Some(cb) = this.on_quit.take() {
                            cb(this, window, cx);
                            this.on_quit = Some(cb);
                        }
                    },
                    cx,
                ))
                .child(self.render_button(
                    "eula-accept-btn",
                    lang.eula_accept(),
                    false,
                    |this, window, cx| {
                        if let Some(cb) = this.on_accept_eula.take() {
                            cb(this, window, cx);
                            this.on_accept_eula = Some(cb);
                        }
                    },
                    cx,
                ))
        };

        let card = div()
            .id("eula-modal-card")
            .w_full()
            .max_w(px(720.0))
            .h_full()
            .max_h(px(560.0))
            .flex()
            .flex_col()
            .gap(px(12.0))
            .p(px(20.0))
            .rounded(px(8.0))
            .bg(rgb(COLOR_PANEL))
            .border_2()
            .border_color(rgb(COLOR_WARNING))
            .child(
                div()
                    .flex_shrink_0()
                    .text_size(px(15.0))
                    .font_weight(FontWeight::BOLD)
                    .text_color(rgb(COLOR_WARNING))
                    .child(SharedString::from(lang.eula_modal_title())),
            )
            .child(body)
            .child(
                div()
                    .flex_shrink_0()
                    .w_full()
                    .flex()
                    .flex_row()
                    .items_center()
                    .justify_between()
                    .gap(px(10.0))
                    .pt(px(8.0))
                    .border_t_1()
                    .border_color(rgb(COLOR_BORDER))
                    .child(lang_control)
                    .child(eula_buttons),
            );

        div()
            .id("eula-modal-backdrop")
            .absolute()
            .inset_0()
            .size_full()
            .p(px(24.0))
            .flex()
            .items_center()
            .justify_center()
            .bg(rgba(COLOR_MODAL_BACKDROP))
            .occlude()
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|this, _event, _window, cx| {
                    if this.lang_menu_open {
                        this.lang_menu_open = false;
                        cx.notify();
                    }
                    cx.stop_propagation();
                }),
            )
            .child(card)
    }

    fn render_version_modal(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let lang = self.language;
        let info = &self.version_info;
        let rows = [
            (lang.about_version(), format!("v{}", info.version)),
            (lang.about_commit(), info.commit.clone()),
            (lang.about_target(), info.target.clone()),
            (lang.about_profile(), info.profile.clone()),
            (lang.about_compiler(), info.rustc.clone()),
            (lang.about_os(), info.os_info.clone()),
        ];

        let mut table = div()
            .w_full()
            .flex()
            .flex_col()
            .rounded(px(6.0))
            .border_1()
            .border_color(rgb(COLOR_BORDER))
            .bg(rgb(COLOR_ROW));

        for (idx, (label, value)) in rows.into_iter().enumerate() {
            let mut row = div()
                .w_full()
                .flex()
                .flex_row()
                .items_start()
                .gap(px(12.0))
                .px(px(12.0))
                .py(px(7.0));
            if idx > 0 {
                row = row.border_t_1().border_color(rgb(COLOR_BORDER));
            }
            let display_val = if value.trim().is_empty() {
                lang.unknown()
            } else {
                value
            };
            row = row
                .child(
                    div()
                        .w(px(170.0))
                        .flex_shrink_0()
                        .text_size(px(12.0))
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(rgb(COLOR_LABEL))
                        .child(SharedString::from(label)),
                )
                .child(
                    div()
                        .flex_1()
                        .min_w(px(0.0))
                        .text_size(px(12.0))
                        .text_color(rgb(COLOR_TEXT))
                        .child(SharedString::from(display_val)),
                );
            table = table.child(row);
        }

        let card = div()
            .id("version-modal-card")
            .w_full()
            .max_w(px(560.0))
            .flex_shrink_0()
            .flex()
            .flex_col()
            .gap(px(14.0))
            .p(px(20.0))
            .rounded(px(8.0))
            .bg(rgb(COLOR_PANEL))
            .border_2()
            .border_color(rgb(COLOR_LABEL))
            .child(
                div()
                    .text_size(px(15.0))
                    .font_weight(FontWeight::BOLD)
                    .text_color(rgb(COLOR_LABEL))
                    .child(SharedString::from(lang.about_title())),
            )
            .child(table)
            .child(
                div()
                    .w_full()
                    .flex()
                    .flex_row()
                    .items_center()
                    .justify_between()
                    .gap(px(10.0))
                    .child(self.render_button(
                        "version-view-eula-btn",
                        lang.about_view_eula(),
                        false,
                        |this, _window, cx| {
                            this.lang_menu_open = false;
                            this.show_eula_readonly = true;
                            cx.notify();
                        },
                        cx,
                    ))
                    .child(self.render_button(
                        "version-ok-btn",
                        lang.about_ok(),
                        false,
                        |this, _window, cx| {
                            this.show_version_modal = false;
                            cx.notify();
                        },
                        cx,
                    )),
            );

        div()
            .id("version-modal-backdrop")
            .absolute()
            .inset_0()
            .size_full()
            .p(px(24.0))
            .flex()
            .items_center()
            .justify_center()
            .bg(rgba(COLOR_MODAL_BACKDROP))
            .occlude()
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|_this, _event, _window, cx| {
                    cx.stop_propagation();
                }),
            )
            .child(card)
    }

    fn render_chipgenie_db_error_modal(
        &self,
        error: &str,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let lang = self.language;
        let card = div()
            .id("chipgenie-db-error-card")
            .w_full()
            .max_w(px(520.0))
            .flex_shrink_0()
            .flex()
            .flex_col()
            .gap(px(12.0))
            .p(px(20.0))
            .rounded(px(8.0))
            .bg(rgb(COLOR_PANEL))
            .border_2()
            .border_color(rgb(COLOR_ERROR))
            .child(
                div()
                    .text_size(px(15.0))
                    .font_weight(FontWeight::BOLD)
                    .text_color(rgb(COLOR_ERROR))
                    .child(lang.chipgenie_db_error_title()),
            )
            .child(
                div()
                    .text_size(px(13.0))
                    .text_color(rgb(COLOR_TEXT))
                    .child(SharedString::from(
                        lang.chipgenie_db_reinstall_body(&self.app_dir_hint),
                    )),
            )
            .child(
                div()
                    .w_full()
                    .px(px(10.0))
                    .py(px(6.0))
                    .rounded(px(4.0))
                    .border_1()
                    .border_color(rgb(COLOR_ERROR))
                    .bg(rgb(COLOR_ROW))
                    .text_size(px(12.0))
                    .text_color(rgb(COLOR_ERROR))
                    .child(SharedString::from(error.to_string())),
            )
            .child(
                div()
                    .w_full()
                    .flex()
                    .flex_row()
                    .justify_end()
                    .gap(px(10.0))
                    .child(self.render_button(
                        "chipgenie-db-quit-btn",
                        lang.quit(),
                        false,
                        |this, window, cx| {
                            if let Some(cb) = this.on_quit.take() {
                                cb(this, window, cx);
                                this.on_quit = Some(cb);
                            }
                        },
                        cx,
                    ))
                    .child(self.render_button(
                        "chipgenie-db-retry-btn",
                        lang.retry(),
                        false,
                        |this, window, cx| {
                            if let Some(cb) = this.on_retry_chipgenie_db.take() {
                                cb(this, window, cx);
                                this.on_retry_chipgenie_db = Some(cb);
                            }
                        },
                        cx,
                    )),
            );

        div()
            .id("chipgenie-db-modal-backdrop")
            .absolute()
            .inset_0()
            .size_full()
            .p(px(24.0))
            .flex()
            .items_center()
            .justify_center()
            .bg(rgba(COLOR_MODAL_BACKDROP))
            .occlude()
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|_this, _event, _window, cx| {
                    cx.stop_propagation();
                }),
            )
            .child(card)
    }

    fn render_toast(&self, id: u64, message: &str, cx: &mut Context<Self>) -> impl IntoElement {
        div()
            .id("toast-notification")
            .absolute()
            .bottom(px(16.0))
            .right(px(16.0))
            .max_w(px(460.0))
            .px(px(14.0))
            .py(px(10.0))
            .flex()
            .flex_row()
            .items_start()
            .gap(px(12.0))
            .rounded(px(6.0))
            .bg(rgb(COLOR_PANEL))
            .border_1()
            .border_color(rgb(COLOR_ACCENT_MSC))
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|_this, _event: &MouseDownEvent, _window, cx| {
                    cx.stop_propagation();
                }),
            )
            .child(
                div()
                    .flex_1()
                    .min_w(px(0.0))
                    .text_size(px(13.0))
                    .text_color(rgb(COLOR_TEXT))
                    .child(SharedString::from(message.to_string())),
            )
            .child(
                div()
                    .id("toast-close-btn")
                    .flex_shrink_0()
                    .px(px(6.0))
                    .py(px(1.0))
                    .rounded(px(4.0))
                    .cursor_pointer()
                    .text_size(px(14.0))
                    .font_weight(FontWeight::BOLD)
                    .text_color(rgb(COLOR_TEXT))
                    .hover(|s| s.bg(rgb(COLOR_ROW_HOVER)))
                    .on_mouse_down(
                        MouseButton::Left,
                        cx.listener(|_this, _event: &MouseDownEvent, _window, cx| {
                            cx.stop_propagation();
                        }),
                    )
                    .on_click(cx.listener(move |this, _event, _window, cx| {
                        this.dismiss_toast(Some(id), cx);
                        cx.stop_propagation();
                    }))
                    .child("×"),
            )
    }
}

impl Render for ChipGenieView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let vp = window.viewport_size();
        let viewport_w = f32::from(vp.width);
        let viewport_h = f32::from(vp.height);
        if (viewport_w - self.last_viewport.0).abs() > 0.5
            || (viewport_h - self.last_viewport.1).abs() > 0.5
        {
            self.last_viewport = (viewport_w, viewport_h);
            self.needs_scrollbar_refresh = true;
        }
        if self.needs_scrollbar_refresh {
            self.needs_scrollbar_refresh = false;
            let weak = cx.entity().downgrade();
            window.on_next_frame(move |_window, cx| {
                let _ = weak.update(cx, |_this, cx| cx.notify());
            });
        }
        let effective_tree_w = clamp_tree_width(self.tree_width, viewport_w);

        let mut root = div()
            .id("chipgenie-root")
            .relative()
            .size_full()
            .min_h(px(0.0))
            .min_w(px(0.0))
            .overflow_hidden()
            .flex()
            .flex_row()
            .bg(rgb(COLOR_BG))
            .text_color(rgb(COLOR_TEXT))
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|this, _event: &MouseDownEvent, _window, cx| {
                    if this.lang_menu_open {
                        this.lang_menu_open = false;
                        cx.notify();
                    }
                }),
            )
            .on_drop::<ExternalPaths>(cx.listener(|this, paths: &ExternalPaths, window, cx| {
                if let Some(path) = paths.paths().first().cloned() {
                    if let Some(cb) = this.on_drop_wdb.take() {
                        cb(path, this, window, cx);
                        this.on_drop_wdb = Some(cb);
                    }
                }
            }))
            .on_mouse_move(cx.listener(move |this, event: &MouseMoveEvent, window, cx| {
                if let Some(drag) = this.resizing_tree {
                    let vp_w = f32::from(window.viewport_size().width);
                    let delta = f32::from(event.position.x) - drag.start_x;
                    let next = clamp_tree_width(drag.start_width + delta, vp_w);
                    if (next - this.tree_width).abs() > 0.5 {
                        this.tree_width = next;
                        cx.notify();
                    }
                } else if let Some(drag) = this.dragging_info_scroll {
                    let usable = (drag.track_height - drag.thumb_height).max(1.0);
                    let delta_y = f32::from(event.position.y) - drag.start_y;
                    let next_offset = (drag.start_offset_y + (delta_y / usable) * drag.max_offset_y)
                        .clamp(0.0, drag.max_offset_y);
                    this.info_scroll_handle
                        .set_offset(gpui::point(px(0.0), px(-next_offset)));
                    cx.notify();
                }
            }))
            .on_mouse_up(
                MouseButton::Left,
                cx.listener(|this, _event: &MouseUpEvent, window, cx| {
                    if this.resizing_tree.take().is_some() {
                        let w = this.tree_width;
                        if let Some(cb) = this.on_tree_width_change.take() {
                            cb(w, this, window, cx);
                            this.on_tree_width_change = Some(cb);
                        }
                        cx.notify();
                    }
                    if this.dragging_info_scroll.take().is_some() {
                        cx.notify();
                    }
                }),
            )
            .on_mouse_up_out(
                MouseButton::Left,
                cx.listener(|this, _event: &MouseUpEvent, window, cx| {
                    if this.resizing_tree.take().is_some() {
                        let w = this.tree_width;
                        if let Some(cb) = this.on_tree_width_change.take() {
                            cb(w, this, window, cx);
                            this.on_tree_width_change = Some(cb);
                        }
                        cx.notify();
                    }
                    if this.dragging_info_scroll.take().is_some() {
                        cx.notify();
                    }
                }),
            );

        root = root
            .child(self.render_tree_pane(effective_tree_w, cx))
            .child(self.render_splitter(effective_tree_w, cx))
            .child(self.render_info_pane(viewport_w, cx));

        if let Some((toast_id, ref toast_msg)) = self.toast {
            root = root.child(self.render_toast(toast_id, toast_msg, cx));
        }

        if self.eula_required {
            root = root.child(self.render_eula_modal(false, cx));
        } else if let Some(ref err) = self.chipgenie_db_error {
            root = root.child(self.render_chipgenie_db_error_modal(err, cx));
        } else if self.needs_chips_db {
            root = root.child(self.render_db_setup_modal(cx));
        } else if self.show_eula_readonly {
            root = root.child(self.render_eula_modal(true, cx));
        } else if self.show_version_modal {
            root = root.child(self.render_version_modal(cx));
        }

        root
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample_report() -> DeviceReport {
        DeviceReport {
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
        }
    }

    #[test]
    fn splits_flash_fields_and_separates_categories() {
        let sections = build_report_sections(&sample_report(), Language::En);
        let titles: Vec<&str> = sections.iter().map(|s| s.title.as_str()).collect();
        assert_eq!(
            titles,
            vec!["Device", "SCSI Inquiry", "Controller", "Flash", "Diagnostics"]
        );

        assert!(sections[0]
            .rows
            .iter()
            .any(|r| r.label == "Speed" && r.value == "High Speed (480 Mbps)"));
        assert_eq!(format_speed_display("Low Speed"), "Low Speed (1.5 Mbps)");
        assert_eq!(format_speed_display("Full Speed"), "Full Speed (12 Mbps)");
        assert_eq!(format_speed_display("SuperSpeed"), "SuperSpeed (5 Gbps)");
        assert_eq!(
            format_speed_display("SuperSpeedPlus"),
            "SuperSpeedPlus (10 Gbps)"
        );

        let flash = &sections[3];
        assert!(flash
            .rows
            .iter()
            .any(|r| r.label == "Flash Part Number" && r.value == "Micron MT29F256G08EBHAF"));
        assert!(flash
            .rows
            .iter()
            .any(|r| r.label == "Flash ID" && r.value == "2CA40832A104"));
        assert!(flash
            .rows
            .iter()
            .any(|r| r.label == "Flash Configuration" && r.value == "1CE/Single Channel [TLC-16K]"));
        assert!(flash
            .rows
            .iter()
            .any(|r| r.label == "Flash Capacity" && r.value == "32GB"));
        // Capacity must not be duplicated inside Flash Configuration or any other flash line.
        assert!(!flash
            .rows
            .iter()
            .filter(|r| r.label != "Flash Capacity")
            .any(|r| r.value.contains("32GB")));
    }

    #[test]
    fn renders_zh_cn_labels() {
        let sections = build_report_sections(&sample_report(), Language::ZhCn);
        assert_eq!(sections[0].title, "设备信息");
        assert_eq!(sections[2].title, "主控信息");
        assert_eq!(sections[3].title, "闪存信息");
        assert!(sections[3]
            .rows
            .iter()
            .any(|r| r.label == "闪存型号" && r.value == "Micron MT29F256G08EBHAF"));
        assert!(sections[3]
            .rows
            .iter()
            .any(|r| r.label == "闪存容量" && r.value == "32GB"));
    }

    #[test]
    fn clamps_tree_width_to_viewport() {
        assert_eq!(clamp_tree_width(340.0, 980.0), 340.0);
        assert_eq!(clamp_tree_width(100.0, 980.0), MIN_TREE_WIDTH);
        assert_eq!(clamp_tree_width(600.0, 620.0), 334.0);
    }

    #[test]
    fn shows_firstchip_u3_replug_notice_in_diagnostics() {
        let mut report = sample_report();
        report.vendor_id = "346D".to_string();
        report.product_id = "5678".to_string();
        report.controller_vendor = Some("FirstChip".to_string());
        report.controller_part = Some("FC3379/ZC3281AB".to_string());
        report.controller_part_number = Some("FC3379/ZC3281AB".to_string());

        let en = build_report_sections(&report, Language::En);
        let en_diag = en.iter().find(|s| s.title == "Diagnostics").unwrap();
        assert!(en_diag
            .rows
            .iter()
            .any(|r| r.label == "Note" && r.tone == InfoTone::Warning && r.value.contains("replug")));

        let zh = build_report_sections(&report, Language::ZhCn);
        let zh_diag = zh.iter().find(|s| s.title == "诊断信息").unwrap();
        assert!(zh_diag
            .rows
            .iter()
            .any(|r| r.label == "提示" && r.tone == InfoTone::Warning && r.value.contains("重新插入")));
    }
}
