#![forbid(unsafe_code)]
//! Persistent UI/layout preferences and OS language detection for desktop.

use std::path::{Path, PathBuf};

use chipgenie_ui::{Language, DEFAULT_TREE_WIDTH, MAX_TREE_WIDTH, MIN_TREE_WIDTH};
use serde::{Deserialize, Serialize};

pub const DEFAULT_WINDOW_WIDTH: f32 = 980.0;
pub const DEFAULT_WINDOW_HEIGHT: f32 = 640.0;
pub const MIN_WINDOW_WIDTH: f32 = 480.0;
pub const MIN_WINDOW_HEIGHT: f32 = 360.0;
pub const EULA_NOT_ACCEPTED: &str = "not-accepted";
pub const EULA_ACCEPTED: &str = "accepted";

fn default_eula() -> String {
    EULA_NOT_ACCEPTED.to_string()
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct UiPreferences {
    /// Whether the user has accepted the license and risk notice (`"not-accepted"` or `"accepted"`).
    #[serde(rename = "EULA", default = "default_eula")]
    pub eula: String,
    /// User-selected language code (`"en"`, `"zh_cn"`). `None` auto-detects
    /// OS language on startup.
    pub language: Option<String>,
    /// Whether to periodically refresh the USB device tree automatically.
    pub auto_refresh: bool,
    /// Saved width of the left USB device tree pane in logical pixels.
    pub tree_width: f32,
    /// Saved window width in logical pixels.
    pub window_width: f32,
    /// Saved window height in logical pixels.
    pub window_height: f32,
}

impl Default for UiPreferences {
    fn default() -> Self {
        Self {
            eula: default_eula(),
            language: None,
            auto_refresh: true,
            tree_width: DEFAULT_TREE_WIDTH,
            window_width: DEFAULT_WINDOW_WIDTH,
            window_height: DEFAULT_WINDOW_HEIGHT,
        }
    }
}

impl UiPreferences {
    pub fn is_eula_accepted(&self) -> bool {
        self.eula == EULA_ACCEPTED
    }

    pub fn accept_eula(&mut self) {
        self.eula = EULA_ACCEPTED.to_string();
    }

    /// Resolve the active language, prioritizing user selection over OS
    /// locale detection and falling back to English.
    pub fn effective_language(&self) -> Language {
        self.language
            .as_deref()
            .and_then(Language::from_code)
            .unwrap_or_else(detect_os_language)
    }

    pub fn sanitize(&mut self) {
        if self.eula != EULA_ACCEPTED {
            self.eula = default_eula();
        }
        if let Some(ref code) = self.language {
            if Language::from_code(code).is_none() {
                self.language = None;
            }
        }
        if !self.tree_width.is_finite() {
            self.tree_width = DEFAULT_TREE_WIDTH;
        }
        self.tree_width = self.tree_width.clamp(MIN_TREE_WIDTH, MAX_TREE_WIDTH);

        if !self.window_width.is_finite() || self.window_width < MIN_WINDOW_WIDTH {
            self.window_width = DEFAULT_WINDOW_WIDTH;
        }
        if !self.window_height.is_finite() || self.window_height < MIN_WINDOW_HEIGHT {
            self.window_height = DEFAULT_WINDOW_HEIGHT;
        }
    }
}

/// Detect the operating system UI language, falling back to English.
pub fn detect_os_language() -> Language {
    if let Some(locale) = sys_locale::get_locale() {
        return Language::from_locale(&locale);
    }
    for var in ["LC_ALL", "LC_MESSAGES", "LANG"] {
        if let Ok(val) = std::env::var(var) {
            if !val.trim().is_empty() {
                return Language::from_locale(&val);
            }
        }
    }
    Language::En
}

/// Resolve the ChipGenie configuration directory. Honors
/// `CHIPGENIE_CONFIG_DIR` (forwarded across `pkexec` on Linux so root reads
/// and writes the real user's settings and converted database).
pub fn config_dir() -> Option<PathBuf> {
    if let Some(dir) = std::env::var_os("CHIPGENIE_CONFIG_DIR").filter(|v| !v.is_empty()) {
        return Some(PathBuf::from(dir));
    }
    dirs::config_dir().map(|dir| dir.join("chipgenie"))
}

/// Resolve the preferences file path.
pub fn preferences_path() -> Option<PathBuf> {
    config_dir().map(|dir| dir.join("preferences.json"))
}

pub fn load_preferences_from(path: &Path) -> UiPreferences {
    let Ok(text) = std::fs::read_to_string(path) else {
        return UiPreferences::default();
    };
    let mut prefs: UiPreferences = serde_json::from_str(&text).unwrap_or_default();
    prefs.sanitize();
    prefs
}

pub fn save_preferences_to(path: &Path, prefs: &UiPreferences) -> Result<(), String> {
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent)
            .map_err(|err| format!("failed to create config dir {}: {err}", parent.display()))?;
    }
    let json = serde_json::to_string_pretty(prefs)
        .map_err(|err| format!("failed to serialize preferences: {err}"))?;
    std::fs::write(path, json)
        .map_err(|err| format!("failed to write preferences {}: {err}", path.display()))
}

pub fn load_preferences() -> UiPreferences {
    preferences_path()
        .map(|p| load_preferences_from(&p))
        .unwrap_or_default()
}

pub fn save_preferences(prefs: &UiPreferences) {
    if let Some(path) = preferences_path() {
        if let Err(err) = save_preferences_to(&path, prefs) {
            eprintln!("chipgenie-desktop: warning: {err}");
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn user_language_overrides_os_detection() {
        let prefs = UiPreferences {
            language: Some("zh_cn".to_string()),
            ..Default::default()
        };
        assert_eq!(prefs.effective_language(), Language::ZhCn);

        let prefs_en = UiPreferences {
            language: Some("en".to_string()),
            ..Default::default()
        };
        assert_eq!(prefs_en.effective_language(), Language::En);
    }

    #[test]
    fn defaults_and_sanitizes_invalid_values() {
        let mut prefs = UiPreferences {
            eula: "maybe".to_string(),
            language: Some("xx_yy".to_string()),
            auto_refresh: true,
            tree_width: 10.0,
            window_width: f32::NAN,
            window_height: 100.0,
        };
        prefs.sanitize();
        assert_eq!(prefs.eula, EULA_NOT_ACCEPTED);
        assert!(!prefs.is_eula_accepted());
        assert_eq!(prefs.language, None);
        assert!(prefs.auto_refresh);
        assert_eq!(prefs.tree_width, MIN_TREE_WIDTH);
        assert_eq!(prefs.window_width, DEFAULT_WINDOW_WIDTH);
        assert_eq!(prefs.window_height, DEFAULT_WINDOW_HEIGHT);
    }

    #[test]
    fn roundtrips_json_preferences() {
        let orig = UiPreferences {
            eula: EULA_ACCEPTED.to_string(),
            language: Some("zh_cn".to_string()),
            auto_refresh: false,
            tree_width: 412.5,
            window_width: 1200.0,
            window_height: 780.0,
        };
        let raw = serde_json::to_string(&orig).unwrap();
        assert!(raw.contains("\"EULA\":\"accepted\""));
        let dir = std::env::temp_dir().join(format!(
            "chipgenie-prefs-test-{}",
            std::process::id()
        ));
        let path = dir.join("preferences.json");
        save_preferences_to(&path, &orig).unwrap();
        let loaded = load_preferences_from(&path);
        let _ = std::fs::remove_dir_all(&dir);
        assert_eq!(loaded, orig);
        assert!(loaded.is_eula_accepted());
    }
}
