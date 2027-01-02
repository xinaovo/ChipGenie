#![forbid(unsafe_code)]
//! Localization strings for ChipGenie UI (English and Simplified Chinese).

/// Supported UI languages.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Language {
    #[default]
    En,
    ZhCn,
}

impl Language {
    pub const ALL: &'static [Language] = &[Language::En, Language::ZhCn];

    /// Short serialized identifier stored in user preferences.
    pub const fn code(self) -> &'static str {
        match self {
            Language::En => "en",
            Language::ZhCn => "zh_cn",
        }
    }

    /// Parse a saved preference code.
    pub fn from_code(code: &str) -> Option<Self> {
        match code.trim().to_ascii_lowercase().as_str() {
            "en" => Some(Language::En),
            "zh_cn" | "zh-cn" => Some(Language::ZhCn),
            _ => None,
        }
    }

    /// Detect UI language from an OS/browser locale tag (e.g. `zh_CN.UTF-8`,
    /// `zh-Hans-CN`). Falls back to English for unsupported locales.
    pub fn from_locale(locale: &str) -> Self {
        let base = locale
            .split(['.', '@'])
            .next()
            .unwrap_or("")
            .trim()
            .to_ascii_lowercase()
            .replace('_', "-");
        if base == "zh"
            || base.starts_with("zh-cn")
            || base.starts_with("zh-hans")
            || base.starts_with("zh-sg")
        {
            Language::ZhCn
        } else {
            Language::En
        }
    }

    /// Native display name shown inside the language dropdown.
    pub const fn display_name(self) -> &'static str {
        match self {
            Language::En => "English",
            Language::ZhCn => "简体中文",
        }
    }

    pub const fn usb_devices(self) -> &'static str {
        match self {
            Language::En => "USB Devices",
            Language::ZhCn => "USB 设备",
        }
    }

    pub const fn refresh(self) -> &'static str {
        match self {
            Language::En => "Refresh",
            Language::ZhCn => "刷新",
        }
    }

    pub const fn auto_refresh(self) -> &'static str {
        match self {
            Language::En => "Auto",
            Language::ZhCn => "自动刷新",
        }
    }

    pub const fn device_info(self) -> &'static str {
        match self {
            Language::En => "Device Info",
            Language::ZhCn => "设备信息",
        }
    }

    pub const fn no_usb_devices(self) -> &'static str {
        match self {
            Language::En => "No USB devices found",
            Language::ZhCn => "未检测到 USB 设备",
        }
    }

    pub const fn prompt_select_tree(self) -> &'static str {
        match self {
            Language::En => "Select a USB device from the list.",
            Language::ZhCn => "请从左侧列表选择一个 USB 设备。",
        }
    }

    pub fn probing(self, label: &str) -> String {
        match self {
            Language::En => format!("Probing {label}..."),
            Language::ZhCn => format!("正在检测 {label}..."),
        }
    }

    pub fn bus_label(self, bus: &str) -> String {
        match self {
            Language::En => format!("Bus {bus}"),
            Language::ZhCn => format!("总线 {bus}"),
        }
    }

    // Category titles
    pub const fn cat_device(self) -> &'static str {
        match self {
            Language::En => "Device",
            Language::ZhCn => "设备信息",
        }
    }

    pub const fn cat_scsi(self) -> &'static str {
        match self {
            Language::En => "SCSI Inquiry",
            Language::ZhCn => "SCSI 查询",
        }
    }

    pub const fn cat_controller(self) -> &'static str {
        match self {
            Language::En => "Controller",
            Language::ZhCn => "主控信息",
        }
    }

    pub fn cat_flash(self, index: Option<usize>) -> String {
        match (self, index) {
            (Language::En, None) => "Flash".to_string(),
            (Language::En, Some(n)) => format!("Flash {n}"),
            (Language::ZhCn, None) => "闪存信息".to_string(),
            (Language::ZhCn, Some(n)) => format!("闪存 {n}"),
        }
    }

    pub const fn cat_diagnostics(self) -> &'static str {
        match self {
            Language::En => "Diagnostics",
            Language::ZhCn => "诊断信息",
        }
    }

    // Field labels
    pub const fn description(self) -> &'static str {
        match self {
            Language::En => "Description",
            Language::ZhCn => "设备描述",
        }
    }

    pub const fn device_type(self) -> &'static str {
        match self {
            Language::En => "Device Type",
            Language::ZhCn => "设备类型",
        }
    }

    pub const fn usb_version(self) -> &'static str {
        match self {
            Language::En => "USB Version",
            Language::ZhCn => "协议版本",
        }
    }

    pub const fn speed(self) -> &'static str {
        match self {
            Language::En => "Speed",
            Language::ZhCn => "当前速度",
        }
    }

    pub const fn max_current(self) -> &'static str {
        match self {
            Language::En => "Max Current",
            Language::ZhCn => "最大电流",
        }
    }

    pub const fn usb_device_id(self) -> &'static str {
        match self {
            Language::En => "USB Device ID",
            Language::ZhCn => "USB 设备 ID",
        }
    }

    pub const fn serial_number(self) -> &'static str {
        match self {
            Language::En => "Serial Number",
            Language::ZhCn => "序列号",
        }
    }

    pub const fn device_vendor(self) -> &'static str {
        match self {
            Language::En => "Device Vendor",
            Language::ZhCn => "设备厂商",
        }
    }

    pub const fn device_name(self) -> &'static str {
        match self {
            Language::En => "Device Name",
            Language::ZhCn => "设备名称",
        }
    }

    pub const fn device_revision(self) -> &'static str {
        match self {
            Language::En => "Device Revision",
            Language::ZhCn => "设备版本",
        }
    }

    pub const fn manufacturer(self) -> &'static str {
        match self {
            Language::En => "Manufacturer",
            Language::ZhCn => "厂商",
        }
    }

    pub const fn product_model(self) -> &'static str {
        match self {
            Language::En => "Product Model",
            Language::ZhCn => "产品型号",
        }
    }

    pub const fn product_revision(self) -> &'static str {
        match self {
            Language::En => "Product Revision",
            Language::ZhCn => "产品版本",
        }
    }

    pub const fn reported_capacity_scsi(self) -> &'static str {
        match self {
            Language::En => "Reported Capacity (SCSI)",
            Language::ZhCn => "报告容量 (SCSI)",
        }
    }

    pub const fn controller_vendor(self) -> &'static str {
        match self {
            Language::En => "Controller Vendor",
            Language::ZhCn => "主控厂商",
        }
    }

    pub const fn controller_part_number(self) -> &'static str {
        match self {
            Language::En => "Controller Part-Number",
            Language::ZhCn => "主控型号",
        }
    }

    pub const fn firmware(self) -> &'static str {
        match self {
            Language::En => "Firmware",
            Language::ZhCn => "固件版本",
        }
    }

    pub const fn flash_part_number(self) -> &'static str {
        match self {
            Language::En => "Flash Part Number",
            Language::ZhCn => "闪存型号",
        }
    }

    pub const fn flash_id(self) -> &'static str {
        match self {
            Language::En => "Flash ID",
            Language::ZhCn => "闪存 ID",
        }
    }

    pub const fn flash_configuration(self) -> &'static str {
        match self {
            Language::En => "Flash Configuration",
            Language::ZhCn => "闪存配置",
        }
    }

    pub const fn flash_capacity(self) -> &'static str {
        match self {
            Language::En => "Flash Capacity",
            Language::ZhCn => "闪存容量",
        }
    }

    pub const fn vendor_probe_error(self) -> &'static str {
        match self {
            Language::En => "Vendor Probe Error",
            Language::ZhCn => "主控探测错误",
        }
    }

    pub const fn scsi_error(self) -> &'static str {
        match self {
            Language::En => "SCSI Error",
            Language::ZhCn => "SCSI 错误",
        }
    }

    pub const fn notice(self) -> &'static str {
        match self {
            Language::En => "Note",
            Language::ZhCn => "提示",
        }
    }

    pub const fn firstchip_u3_replug_note(self) -> &'static str {
        match self {
            Language::En => "FirstChip USB 3.0 (FC3379/ZC3281) controllers may enter an unresponsive mode after vendor probing; unplug and replug the drive to use it normally.",
            Language::ZhCn => "一芯 USB 3.0（FC3379/ZC3281）主控在探测后可能进入无响应状态；如需继续正常使用，请拔出并重新插入 U 盘。",
        }
    }

    pub const fn db_missing_title(self) -> &'static str {
        match self {
            Language::En => "ChipGenius Database Required",
            Language::ZhCn => "需要导入 ChipGenius 数据库",
        }
    }

    pub const fn db_missing_body(self) -> &'static str {
        match self {
            Language::En => "No valid converted ChipGenius database (chips.toml) was found. Drag and drop Chips.wdb here or select the file to convert it locally to UTF-8 TOML. ChipGenie does not distribute ChipGenius's database.",
            Language::ZhCn => "未找到有效的已转换 ChipGenius 数据库（chips.toml）。请将 Chips.wdb 拖放到此处，或选择文件在本地转换为 UTF-8 TOML。ChipGenie 不分发 ChipGenius 数据库。",
        }
    }

    pub const fn db_drop_hint(self) -> &'static str {
        match self {
            Language::En => "Drop Chips.wdb here",
            Language::ZhCn => "将 Chips.wdb 拖放到此处",
        }
    }

    pub const fn select_wdb(self) -> &'static str {
        match self {
            Language::En => "Select Chips.wdb...",
            Language::ZhCn => "选择 Chips.wdb...",
        }
    }

    pub const fn converting_wdb(self) -> &'static str {
        match self {
            Language::En => "Converting Chips.wdb...",
            Language::ZhCn => "正在转换 Chips.wdb...",
        }
    }

    pub const fn chipgenie_db_error_title(self) -> &'static str {
        match self {
            Language::En => "ChipGenie Database Missing or Invalid",
            Language::ZhCn => "ChipGenie 数据库缺失或无效",
        }
    }

    pub fn chipgenie_db_reinstall_body(self, dir_hint: &str) -> String {
        match self {
            Language::En => format!(
                "ChipGenie's own database (chipgenie.toml) is missing or invalid. Please reinstall ChipGenie or extract chipgenie.toml from the distribution archive into:\n{dir_hint}"
            ),
            Language::ZhCn => format!(
                "ChipGenie 自带数据库（chipgenie.toml）缺失或无效。请重新安装 ChipGenie，或从发行包中提取 chipgenie.toml 并放置到以下目录：\n{dir_hint}"
            ),
        }
    }

    pub const fn retry(self) -> &'static str {
        match self {
            Language::En => "Retry",
            Language::ZhCn => "重试",
        }
    }

    pub const fn quit(self) -> &'static str {
        match self {
            Language::En => "Quit",
            Language::ZhCn => "退出",
        }
    }

    pub const fn chipgenie_db_missing(self) -> &'static str {
        match self {
            Language::En => "ChipGenie database (chipgenie.toml) was not found. Reinstall ChipGenie or extract it from the distribution.",
            Language::ZhCn => "未找到 ChipGenie 数据库（chipgenie.toml）。请重新安装 ChipGenie 或从发行包中提取。",
        }
    }

    pub fn chipgenie_db_invalid(self, err: &str) -> String {
        match self {
            Language::En => format!("ChipGenie database (chipgenie.toml) is invalid: {err}. Reinstall ChipGenie or extract it from the distribution."),
            Language::ZhCn => format!("ChipGenie 数据库（chipgenie.toml）无效：{err}。请重新安装 ChipGenie 或从发行包中提取。"),
        }
    }

    pub fn wdb_convert_failed(self, err: &str) -> String {
        match self {
            Language::En => format!("Failed to convert Chips.wdb: {err}"),
            Language::ZhCn => format!("转换 Chips.wdb 失败：{err}"),
        }
    }

    pub fn chips_db_converted(self, date: &str, usb: usize, flash: usize) -> String {
        match self {
            Language::En => {
                format!("Converted Chips.wdb ({date}): {usb} USB entries, {flash} flash entries.")
            }
            Language::ZhCn => {
                format!("已转换 Chips.wdb（{date}）：{usb} 条 USB 记录，{flash} 条闪存记录。")
            }
        }
    }

    pub const fn unknown(self) -> &'static str {
        match self {
            Language::En => "Unknown",
            Language::ZhCn => "未知",
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_locales_with_english_fallback() {
        assert_eq!(Language::from_locale("zh_CN.UTF-8"), Language::ZhCn);
        assert_eq!(Language::from_locale("zh-CN"), Language::ZhCn);
        assert_eq!(Language::from_locale("zh-Hans-CN"), Language::ZhCn);
        assert_eq!(Language::from_locale("zh"), Language::ZhCn);
        assert_eq!(Language::from_locale("zh_SG"), Language::ZhCn);
        assert_eq!(Language::from_locale("en_US.UTF-8"), Language::En);
        assert_eq!(Language::from_locale("fr_FR"), Language::En);
        assert_eq!(Language::from_locale(""), Language::En);
    }

    #[test]
    fn roundtrips_saved_language_codes() {
        for lang in Language::ALL {
            assert_eq!(Language::from_code(lang.code()), Some(*lang));
        }
        assert_eq!(Language::from_code("invalid"), None);
    }

    #[test]
    fn chipgenie_db_error_messages_mention_reinstall_and_dir() {
        for lang in Language::ALL {
            let body = lang.chipgenie_db_reinstall_body("/opt/chipgenie");
            assert!(body.contains("chipgenie.toml"));
            assert!(body.contains("/opt/chipgenie"));
            assert!(!lang.retry().is_empty());
            assert!(!lang.quit().is_empty());
        }
    }
}
