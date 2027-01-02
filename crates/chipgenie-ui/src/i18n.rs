#![forbid(unsafe_code)]
//! Localization helpers backed by compile-time `rust-i18n` TOML files under
//! `crates/chipgenie-ui/locales/`.

use rust_i18n::t;

/// Supported UI languages.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Language {
    #[default]
    En,
    ZhCn,
    ZhTw,
    Ru,
    Es,
    Ja,
    Ko,
}

impl Language {
    pub const ALL: &'static [Language] = &[
        Language::En,
        Language::ZhCn,
        Language::ZhTw,
        Language::Ru,
        Language::Es,
        Language::Ja,
        Language::Ko,
    ];

    /// Return all supported languages with `system_lang` placed first
    /// (preserving the default order for the remaining entries).
    pub fn ordered_for_system(system_lang: Language) -> Vec<Language> {
        let mut out = Vec::with_capacity(Self::ALL.len());
        out.push(system_lang);
        for &lang in Self::ALL {
            if lang != system_lang {
                out.push(lang);
            }
        }
        out
    }

    /// Locale tag matching the TOML filename under `locales/`.
    pub const fn locale_tag(self) -> &'static str {
        match self {
            Language::En => "en",
            Language::ZhCn => "zh-CN",
            Language::ZhTw => "zh-TW",
            Language::Ru => "ru",
            Language::Es => "es",
            Language::Ja => "ja",
            Language::Ko => "ko",
        }
    }

    /// Short serialized identifier stored in user preferences.
    pub const fn code(self) -> &'static str {
        match self {
            Language::En => "en",
            Language::ZhCn => "zh_cn",
            Language::ZhTw => "zh_tw",
            Language::Ru => "ru",
            Language::Es => "es",
            Language::Ja => "ja",
            Language::Ko => "ko",
        }
    }

    /// Parse a saved preference code.
    pub fn from_code(code: &str) -> Option<Self> {
        match code.trim().to_ascii_lowercase().as_str() {
            "en" => Some(Language::En),
            "zh_cn" | "zh-cn" => Some(Language::ZhCn),
            "zh_tw" | "zh-tw" | "zh_hant" | "zh-hant" => Some(Language::ZhTw),
            "ru" => Some(Language::Ru),
            "es" => Some(Language::Es),
            "ja" => Some(Language::Ja),
            "ko" => Some(Language::Ko),
            _ => None,
        }
    }

    /// Detect UI language from an OS locale tag (e.g. `zh_CN.UTF-8`,
    /// `zh-Hant-TW`, `ru_RU.UTF-8`, `es-MX`, `ja_JP.UTF-8`, `ko_KR.UTF-8`).
    /// Falls back to English for unsupported locales.
    pub fn from_locale(locale: &str) -> Self {
        let base = locale
            .split(['.', '@'])
            .next()
            .unwrap_or("")
            .trim()
            .to_ascii_lowercase()
            .replace('_', "-");
        if base.starts_with("zh-tw")
            || base.starts_with("zh-hk")
            || base.starts_with("zh-mo")
            || base.starts_with("zh-hant")
        {
            Language::ZhTw
        } else if base == "zh"
            || base.starts_with("zh-cn")
            || base.starts_with("zh-hans")
            || base.starts_with("zh-sg")
        {
            Language::ZhCn
        } else if base == "ru" || base.starts_with("ru-") {
            Language::Ru
        } else if base == "es" || base.starts_with("es-") {
            Language::Es
        } else if base == "ja" || base.starts_with("ja-") {
            Language::Ja
        } else if base == "ko" || base.starts_with("ko-") {
            Language::Ko
        } else {
            Language::En
        }
    }

    /// Native display name shown inside the language dropdown.
    pub const fn display_name(self) -> &'static str {
        match self {
            Language::En => "English",
            Language::ZhCn => "简体中文",
            Language::ZhTw => "繁體中文",
            Language::Ru => "Русский",
            Language::Es => "Español",
            Language::Ja => "日本語",
            Language::Ko => "한국어",
        }
    }

    fn tr(self, key: &str) -> String {
        t!(key, locale = self.locale_tag()).into_owned()
    }

    pub fn usb_devices(self) -> String {
        self.tr("usb_devices")
    }

    pub fn refresh(self) -> String {
        self.tr("refresh")
    }

    pub fn auto_refresh(self) -> String {
        self.tr("auto_refresh")
    }

    pub fn device_info(self) -> String {
        self.tr("device_info")
    }

    pub fn no_usb_devices(self) -> String {
        self.tr("no_usb_devices")
    }

    pub fn prompt_select_tree(self) -> String {
        self.tr("prompt_select_tree")
    }

    pub fn probing(self, label: &str) -> String {
        t!("probing", locale = self.locale_tag(), label = label).into_owned()
    }

    pub fn bus_label(self, bus: &str) -> String {
        t!("bus_label", locale = self.locale_tag(), bus = bus).into_owned()
    }

    // Category titles
    pub fn cat_device(self) -> String {
        self.tr("cat_device")
    }

    pub fn cat_scsi(self) -> String {
        self.tr("cat_scsi")
    }

    pub fn cat_controller(self) -> String {
        self.tr("cat_controller")
    }

    pub fn cat_flash(self, index: Option<usize>) -> String {
        match index {
            None => self.tr("cat_flash"),
            Some(n) => t!("cat_flash_n", locale = self.locale_tag(), n = n).into_owned(),
        }
    }

    pub fn cat_diagnostics(self) -> String {
        self.tr("cat_diagnostics")
    }

    // Field labels
    pub fn description(self) -> String {
        self.tr("description")
    }

    pub fn device_type(self) -> String {
        self.tr("device_type")
    }

    pub fn usb_version(self) -> String {
        self.tr("usb_version")
    }

    pub fn speed(self) -> String {
        self.tr("speed")
    }

    pub fn max_current(self) -> String {
        self.tr("max_current")
    }

    pub fn usb_device_id(self) -> String {
        self.tr("usb_device_id")
    }

    pub fn serial_number(self) -> String {
        self.tr("serial_number")
    }

    pub fn device_vendor(self) -> String {
        self.tr("device_vendor")
    }

    pub fn device_name(self) -> String {
        self.tr("device_name")
    }

    pub fn device_revision(self) -> String {
        self.tr("device_revision")
    }

    pub fn manufacturer(self) -> String {
        self.tr("manufacturer")
    }

    pub fn product_model(self) -> String {
        self.tr("product_model")
    }

    pub fn product_revision(self) -> String {
        self.tr("product_revision")
    }

    pub fn reported_capacity_scsi(self) -> String {
        self.tr("reported_capacity_scsi")
    }

    pub fn controller_vendor(self) -> String {
        self.tr("controller_vendor")
    }

    pub fn controller_part_number(self) -> String {
        self.tr("controller_part_number")
    }

    pub fn firmware(self) -> String {
        self.tr("firmware")
    }

    pub fn flash_part_number(self) -> String {
        self.tr("flash_part_number")
    }

    pub fn flash_id(self) -> String {
        self.tr("flash_id")
    }

    pub fn flash_configuration(self) -> String {
        self.tr("flash_configuration")
    }

    pub fn flash_capacity(self) -> String {
        self.tr("flash_capacity")
    }

    pub fn vendor_probe_error(self) -> String {
        self.tr("vendor_probe_error")
    }

    pub fn scsi_error(self) -> String {
        self.tr("scsi_error")
    }

    pub fn notice(self) -> String {
        self.tr("notice")
    }

    pub fn firstchip_u3_replug_note(self) -> String {
        self.tr("firstchip_u3_replug_note")
    }

    pub fn db_missing_title(self) -> String {
        self.tr("db_missing_title")
    }

    pub fn db_missing_body(self) -> String {
        self.tr("db_missing_body")
    }

    pub fn db_drop_hint(self) -> String {
        self.tr("db_drop_hint")
    }

    pub fn select_wdb(self) -> String {
        self.tr("select_wdb")
    }

    pub fn converting_wdb(self) -> String {
        self.tr("converting_wdb")
    }

    pub fn chipgenie_db_error_title(self) -> String {
        self.tr("chipgenie_db_error_title")
    }

    pub fn chipgenie_db_reinstall_body(self, dir_hint: &str) -> String {
        t!(
            "chipgenie_db_reinstall_body",
            locale = self.locale_tag(),
            dir = dir_hint
        )
        .into_owned()
    }

    pub fn retry(self) -> String {
        self.tr("retry")
    }

    pub fn quit(self) -> String {
        self.tr("quit")
    }

    pub fn chipgenie_db_missing(self) -> String {
        self.tr("chipgenie_db_missing")
    }

    pub fn chipgenie_db_invalid(self, err: &str) -> String {
        t!("chipgenie_db_invalid", locale = self.locale_tag(), err = err).into_owned()
    }

    pub fn wdb_convert_failed(self, err: &str) -> String {
        t!("wdb_convert_failed", locale = self.locale_tag(), err = err).into_owned()
    }

    pub fn chips_db_converted(self, date: &str, usb: usize, flash: usize) -> String {
        t!(
            "chips_db_converted",
            locale = self.locale_tag(),
            date = date,
            usb = usb,
            flash = flash
        )
        .into_owned()
    }

    pub fn unknown(self) -> String {
        self.tr("unknown")
    }

    // EULA / License & Risk Notice
    pub fn eula_modal_title(self) -> String {
        self.tr("eula.modal_title")
    }

    pub fn eula_accept(self) -> String {
        self.tr("eula.accept")
    }

    pub fn eula_decline(self) -> String {
        self.tr("eula.decline")
    }

    pub fn eula_license_heading(self) -> String {
        self.tr("eula.license_heading")
    }

    pub fn eula_license_body(self) -> String {
        self.tr("eula.license_body")
    }

    pub fn eula_disclaimer_heading(self) -> String {
        self.tr("eula.disclaimer_heading")
    }

    pub fn eula_warning_lead(self) -> String {
        self.tr("eula.warning_lead")
    }

    pub fn eula_intro_paragraphs(self) -> Vec<String> {
        vec![self.tr("eula.intro_1"), self.tr("eula.intro_2")]
    }

    pub fn eula_risks_heading(self) -> String {
        self.tr("eula.risks_heading")
    }

    pub fn eula_risks_intro(self) -> String {
        self.tr("eula.risks_intro")
    }

    pub fn eula_risk_items(self) -> Vec<String> {
        (1..=6).map(|i| self.tr(&format!("eula.risk_{i}"))).collect()
    }

    pub fn eula_before_heading(self) -> String {
        self.tr("eula.before_heading")
    }

    pub fn eula_before_items(self) -> Vec<String> {
        (1..=5)
            .map(|i| self.tr(&format!("eula.before_{i}")))
            .collect()
    }

    pub fn eula_liability_heading(self) -> String {
        self.tr("eula.liability_heading")
    }

    pub fn eula_liability_paragraphs(self) -> Vec<String> {
        vec![self.tr("eula.liability_1"), self.tr("eula.liability_2")]
    }

    pub fn eula_closing(self) -> String {
        self.tr("eula.closing")
    }

    // About / Version Information modal
    pub fn about_title(self) -> String {
        self.tr("about.title")
    }

    pub fn about_version(self) -> String {
        self.tr("about.version")
    }

    pub fn about_commit(self) -> String {
        self.tr("about.commit")
    }

    pub fn about_target(self) -> String {
        self.tr("about.target")
    }

    pub fn about_profile(self) -> String {
        self.tr("about.profile")
    }

    pub fn about_compiler(self) -> String {
        self.tr("about.compiler")
    }

    pub fn about_os(self) -> String {
        self.tr("about.os")
    }

    pub fn about_view_eula(self) -> String {
        self.tr("about.view_eula")
    }

    pub fn about_ok(self) -> String {
        self.tr("about.ok")
    }
}

/// Update `rust-i18n`'s global active locale.
pub fn set_active_locale(lang: Language) {
    rust_i18n::set_locale(lang.locale_tag());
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
        assert_eq!(Language::from_locale("zh_TW.UTF-8"), Language::ZhTw);
        assert_eq!(Language::from_locale("zh-Hant-TW"), Language::ZhTw);
        assert_eq!(Language::from_locale("zh_HK.UTF-8"), Language::ZhTw);
        assert_eq!(Language::from_locale("zh-MO"), Language::ZhTw);
        assert_eq!(Language::from_locale("ru_RU.UTF-8"), Language::Ru);
        assert_eq!(Language::from_locale("ru"), Language::Ru);
        assert_eq!(Language::from_locale("es_ES.UTF-8"), Language::Es);
        assert_eq!(Language::from_locale("es-MX"), Language::Es);
        assert_eq!(Language::from_locale("es"), Language::Es);
        assert_eq!(Language::from_locale("ja_JP.UTF-8"), Language::Ja);
        assert_eq!(Language::from_locale("ja"), Language::Ja);
        assert_eq!(Language::from_locale("ko_KR.UTF-8"), Language::Ko);
        assert_eq!(Language::from_locale("ko"), Language::Ko);
        assert_eq!(Language::from_locale("en_US.UTF-8"), Language::En);
        assert_eq!(Language::from_locale("fr_FR"), Language::En);
        assert_eq!(Language::from_locale(""), Language::En);
    }

    #[test]
    fn ordered_for_system_places_system_language_first_without_duplicates() {
        for &sys in Language::ALL {
            let ordered = Language::ordered_for_system(sys);
            assert_eq!(ordered.len(), Language::ALL.len());
            assert_eq!(ordered[0], sys);
            assert_eq!(ordered.iter().filter(|&&l| l == sys).count(), 1);
        }
    }

    #[test]
    fn roundtrips_saved_language_codes() {
        for lang in Language::ALL {
            assert_eq!(Language::from_code(lang.code()), Some(*lang));
        }
        assert_eq!(Language::from_code("zh-hant"), Some(Language::ZhTw));
        assert_eq!(Language::from_code("invalid"), None);
    }

    #[test]
    fn all_toml_translations_load_and_do_not_leak_keys() {
        for &lang in Language::ALL {
            let body = lang.chipgenie_db_reinstall_body("/opt/chipgenie");
            assert!(body.contains("chipgenie.toml"));
            assert!(body.contains("/opt/chipgenie"));
            assert!(!lang.retry().is_empty());
            assert!(!lang.quit().is_empty());
            assert!(!lang.display_name().is_empty());
            assert!(lang.cat_flash(Some(2)).contains('2'));
            assert!(lang.chips_db_converted("2020-01-01", 10, 20).contains("10"));
            assert!(lang.probing("1234:5678").contains("1234:5678"));
            assert!(!lang.eula_modal_title().starts_with("eula."));
            assert!(!lang.eula_license_body().starts_with("eula."));
            assert!(lang.eula_license_heading().contains("GPL"));
            assert_eq!(lang.eula_risk_items().len(), 6);
            assert_eq!(lang.eula_before_items().len(), 5);
            assert!(lang.eula_risk_items().iter().all(|s| !s.starts_with("eula.")));
            assert!(lang.eula_before_items().iter().all(|s| !s.starts_with("eula.")));
            assert!(!lang.about_title().starts_with("about."));
            assert!(!lang.about_version().starts_with("about."));
            assert!(!lang.about_commit().starts_with("about."));
            assert!(!lang.about_target().starts_with("about."));
            assert!(!lang.about_profile().starts_with("about."));
            assert!(!lang.about_compiler().starts_with("about."));
            assert!(!lang.about_os().starts_with("about."));
            assert!(!lang.about_view_eula().starts_with("about."));
            assert!(!lang.about_ok().starts_with("about."));
        }
    }
}
