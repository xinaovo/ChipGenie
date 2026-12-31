#![forbid(unsafe_code)]
//! ChipGenie UTF-8 TOML database parsing, compile-time embedding and lookups.
//!
//! External `--db` databases are parsed from UTF-8 TOML at runtime. The built-in
//! fallback database is converted from `data/chips.toml` into static Rust data
//! at compile time by a PyMeta macro, so no TOML parsing is needed for it.
//! ChipGenie does not parse the legacy binary `Chips.wdb` format and contains
//! no GBK decoder; conversion from legacy files is handled offline by
//! `scripts/convert_wdb_to_toml.py`.

use std::borrow::Cow;
use std::fmt;
use std::path::Path;

#[cfg(feature = "embedded-db")]
use pymeta::pymeta_func;
use serde::Deserialize;

/// Error returned while loading or validating a TOML database.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum DbError {
    /// Date field is not ASCII `YYYY-MM-DD`.
    InvalidDate(String),
    /// TOML syntax/deserialisation error.
    InvalidToml(String),
    /// Unsupported TOML `format_version`.
    UnsupportedFormatVersion(u32),
    /// Invalid record inside the TOML database.
    InvalidTomlRecord(String),
    /// Filesystem error.
    Io(String),
}

impl fmt::Display for DbError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            DbError::InvalidDate(date) => {
                write!(f, "invalid database date {date:?} (expected YYYY-MM-DD)")
            }
            DbError::InvalidToml(msg) => write!(f, "invalid TOML database: {msg}"),
            DbError::UnsupportedFormatVersion(version) => {
                write!(
                    f,
                    "unsupported database format_version {version} (expected 1)"
                )
            }
            DbError::InvalidTomlRecord(msg) => write!(f, "invalid database record: {msg}"),
            DbError::Io(msg) => write!(f, "failed to read database: {msg}"),
        }
    }
}

impl std::error::Error for DbError {}

/// One row from the USB device table.
///
/// Text fields use [`Cow`] so the compile-time embedded database can borrow
/// static string literals while runtime-loaded files own their parsed text.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UsbEntry {
    /// Vendor ID (typically 4 hex characters).
    pub vid: Cow<'static, str>,
    /// Product ID (4 hex characters or `*`).
    pub pid: Cow<'static, str>,
    /// Controller/chip vendor column.
    pub chip_vendor: Cow<'static, str>,
    /// Controller/chip model column.
    pub chip_model: Cow<'static, str>,
    /// Brand vendor column.
    pub brand_vendor: Cow<'static, str>,
    /// Description/note column.
    pub description_or_note: Cow<'static, str>,
    /// Tool version column.
    pub tool_version: Cow<'static, str>,
}

/// One `[nCE]part-number` entry on a flash table line.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FlashPart {
    /// Number of chip enables the part uses.
    pub ce_count: u32,
    /// Flash part number.
    pub part_number: Cow<'static, str>,
}

/// One row from the flash table.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FlashEntry {
    /// First 8 hex characters of the flash ID, uppercase.
    pub prefix: Cow<'static, str>,
    /// Flash cell kind (`SLC`, `MLC`, `TLC`, `QLC`).
    pub kind: Cow<'static, str>,
    /// Page size token, e.g. `16K`.
    pub page_size: Cow<'static, str>,
    /// Part list in insertion order.
    pub parts: Cow<'static, [FlashPart]>,
    /// Canonical reconstructed database line.
    pub raw_line: Cow<'static, str>,
}

impl FlashEntry {
    /// Choose the part whose CE count matches `ce_count`, or the first part.
    ///
    /// ChipGenius walks the part list and keeps the last matching entry, so
    /// duplicate CE entries resolve to the later part listed in the database.
    pub fn select_part(&self, ce_count: u32) -> Option<&FlashPart> {
        self.parts
            .iter()
            .rev()
            .find(|part| part.ce_count == ce_count)
            .or_else(|| self.parts.first())
    }
}

/// Parsed database contents.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Database {
    /// Header date string (`YYYY-MM-DD`).
    pub header_date: Cow<'static, str>,
    /// USB device rows in insertion order.
    pub usb_entries: Cow<'static, [UsbEntry]>,
    /// Flash rows in insertion order.
    pub flash_entries: Cow<'static, [FlashEntry]>,
}

/// Convert `data/chips.toml` into Rust static data at compile time.
///
/// The TOML is parsed and validated by Python's `tomllib` inside the PyMeta
/// procedural macro; invalid data fails the Rust build instead of the runtime.
/// `build.rs` declares the TOML as a build input so edits trigger re-expansion.
#[cfg(feature = "embedded-db")]
#[pymeta_func]
embedded_database! {
    import os;
    import re;
    import tomllib;
    from pathlib import Path;

    db_path = (Path(os.getenv("CARGO_MANIFEST_DIR")) / "../../data/chips.toml").resolve();
    extra_db_path = (Path(os.getenv("CARGO_MANIFEST_DIR")) / "../../data/chipgenie.toml").resolve();

    def load_one(path):{
        handle = open(path, "rb");
        loaded = tomllib.load(handle);
        handle.close();
        fv = loaded.get("format_version");
        if fv != 1:{
            raise ValueError("unsupported database format_version " + repr(fv) + " (expected 1)");
        }
        dt = loaded.get("date");
        if not isinstance(dt, str) or re.fullmatch("[0-9]{4}-[0-9]{2}-[0-9]{2}", dt) is None:{
            raise ValueError("invalid database date " + repr(dt) + " (expected YYYY-MM-DD)");
        }
        u_rows = [];
        for entry in loaded.get("usb", []):{
            vid = entry["vid"];
            pid = entry["pid"];
            if not isinstance(vid, str) or not isinstance(pid, str) or vid.strip() == "" or pid.strip() == "":{
                raise ValueError("USB entry is missing vid or pid");
            }
            u_rows.append({
                "vid": vid,
                "pid": pid,
                "chip_vendor": entry.get("chip_vendor", ""),
                "chip_model": entry.get("chip_model", ""),
                "brand_vendor": entry.get("brand_vendor", ""),
                "description": entry.get("description", ""),
                "tool_version": entry.get("tool_version", ""),
            });
        }
        allowed_kinds = {"SLC", "MLC", "TLC", "QLC"};
        f_rows = [];
        for entry in loaded.get("flash", []):{
            raw_flash_id = entry["flash_id"];
            prefix = raw_flash_id.strip().upper();
            if len(prefix) != 8 or re.fullmatch("[0-9A-F]{8}", prefix) is None:{
                raise ValueError("invalid flash_id " + repr(raw_flash_id) + " (expected 8 hex digits)");
            }
            kind = entry["kind"];
            if kind not in allowed_kinds:{
                raise ValueError("invalid flash kind " + repr(kind));
            }
            page_size = entry["page_size"];
            if not isinstance(page_size, str) or page_size.strip() == "":{
                raise ValueError("flash " + prefix + " has empty page_size");
            }
            raw_parts = entry["parts"];
            if len(raw_parts) == 0:{
                raise ValueError("flash " + prefix + " has no parts");
            }
            parts = [];
            for raw_part in raw_parts:{
                ce = raw_part["ce"];
                part_number = raw_part["part"];
                if not isinstance(ce, int) or isinstance(ce, bool) or ce < 0 or ce > 4294967295:{
                    raise ValueError("flash " + prefix + " has invalid CE count");
                }
                if not isinstance(part_number, str) or part_number.strip() == "":{
                    raise ValueError("flash " + prefix + " has an empty part number");
                }
                parts.append({"ce": ce, "part": part_number});
            }
            part_text = "#".join("[" + str(part["ce"]) + "CE]" + part["part"] for part in parts);
            raw_line = prefix + kind + "-" + page_size + " " + part_text;
            f_rows.append({
                "prefix": prefix,
                "kind": kind,
                "page_size": page_size,
                "parts": parts,
                "raw_line": raw_line,
            });
        }
        return (dt, u_rows, f_rows);
    }

    date, usb_rows, flash_rows = load_one(db_path);
    if extra_db_path.is_file():{
        extra_date, extra_usb, extra_flash = load_one(extra_db_path);
        if extra_date > date:{
            date = extra_date;
        }
        usb_rows = extra_usb + usb_rows;
        flash_rows = extra_flash + flash_rows;
    }

    return {{
        static EMBEDDED_DATABASE: Database = Database {
            header_date: Cow::Borrowed($lit(date)$),
            usb_entries: Cow::Borrowed(&[
                $for row in usb_rows:{
                    UsbEntry {
                        vid: Cow::Borrowed($lit(row["vid"])$),
                        pid: Cow::Borrowed($lit(row["pid"])$),
                        chip_vendor: Cow::Borrowed($lit(row["chip_vendor"])$),
                        chip_model: Cow::Borrowed($lit(row["chip_model"])$),
                        brand_vendor: Cow::Borrowed($lit(row["brand_vendor"])$),
                        description_or_note: Cow::Borrowed($lit(row["description"])$),
                        tool_version: Cow::Borrowed($lit(row["tool_version"])$),
                    },
                }
            ]),
            flash_entries: Cow::Borrowed(&[
                $for row in flash_rows:{
                    FlashEntry {
                        prefix: Cow::Borrowed($lit(row["prefix"])$),
                        kind: Cow::Borrowed($lit(row["kind"])$),
                        page_size: Cow::Borrowed($lit(row["page_size"])$),
                        parts: Cow::Borrowed(&[
                            $for part in row["parts"]:{
                                FlashPart {
                                    ce_count: $part["ce"]$,
                                    part_number: Cow::Borrowed($lit(part["part"])$),
                                },
                            }
                        ]),
                        raw_line: Cow::Borrowed($lit(row["raw_line"])$),
                    },
                }
            ]),
        };
    }};
}

#[cfg(feature = "embedded-db")]
embedded_database!();

impl Database {
    /// Load and validate a UTF-8 TOML database from disk.
    pub fn from_file(path: &Path) -> Result<Self, DbError> {
        let text = std::fs::read_to_string(path).map_err(|e| DbError::Io(e.to_string()))?;
        parse_toml_database(&text)
    }

    /// Load and merge multiple UTF-8 TOML databases in order. Later files
    /// overlay earlier files, taking precedence on matching USB VID/PID and
    /// flash ID prefixes.
    pub fn from_files<P: AsRef<Path>>(paths: &[P]) -> Result<Self, DbError> {
        let mut iter = paths.iter();
        let first = iter
            .next()
            .ok_or_else(|| DbError::Io("no database paths provided".to_string()))?;
        let mut merged = Self::from_file(first.as_ref())?;
        for path in iter {
            let overlay = Self::from_file(path.as_ref())?;
            merged = merged.merge(&overlay);
        }
        Ok(merged)
    }

    /// Merge `overlay` on top of `self`, placing overlay entries ahead of
    /// base entries so overlay rows take precedence during lookup.
    pub fn merge(&self, overlay: &Database) -> Self {
        let header_date = if overlay.header_date.as_ref() > self.header_date.as_ref() {
            overlay.header_date.clone()
        } else {
            self.header_date.clone()
        };

        let mut usb_entries =
            Vec::with_capacity(overlay.usb_entries.len() + self.usb_entries.len());
        usb_entries.extend(overlay.usb_entries.iter().cloned());
        usb_entries.extend(self.usb_entries.iter().cloned());

        let mut flash_entries =
            Vec::with_capacity(overlay.flash_entries.len() + self.flash_entries.len());
        flash_entries.extend(overlay.flash_entries.iter().cloned());
        flash_entries.extend(self.flash_entries.iter().cloned());

        Database {
            header_date,
            usb_entries: Cow::Owned(usb_entries),
            flash_entries: Cow::Owned(flash_entries),
        }
    }

    /// Parse a TOML database from a string.
    pub fn from_toml_str(text: &str) -> Result<Self, DbError> {
        parse_toml_database(text)
    }

    /// Return the database embedded at compile time.
    ///
    /// The data is already validated Rust static data generated by PyMeta from
    /// `data/chips.toml`; this only clones the borrowed `Cow` handles.
    #[cfg(feature = "embedded-db")]
    pub fn embedded() -> Self {
        EMBEDDED_DATABASE.clone()
    }

    /// Find a USB row for `vid`/`pid`.
    ///
    /// Matching is ASCII case-insensitive. An exact PID row wins over a `*`
    /// wildcard PID row; ties keep the first row in insertion order.
    pub fn match_usb(&self, vid: &str, pid: &str) -> Option<&UsbEntry> {
        let mut wildcard = None;
        for entry in self.usb_entries.iter() {
            if !entry.vid.eq_ignore_ascii_case(vid) {
                continue;
            }
            if entry.pid.eq_ignore_ascii_case(pid) {
                return Some(entry);
            }
            if entry.pid.as_ref() == "*" && wildcard.is_none() {
                wildcard = Some(entry);
            }
        }
        wildcard
    }

    /// Look up a flash entry using the first 8 hex characters of `flash_id`.
    pub fn lookup_flash(&self, flash_id: &str) -> Option<&FlashEntry> {
        let trimmed = flash_id.trim();
        if trimmed.len() < 8 {
            return None;
        }
        let prefix = trimmed.get(0..8)?;
        if !prefix.bytes().all(|b| b.is_ascii_hexdigit()) {
            return None;
        }
        self.flash_entries
            .iter()
            .find(|entry| entry.prefix.eq_ignore_ascii_case(prefix))
    }
}

fn is_ascii_date(bytes: &[u8]) -> bool {
    if bytes.len() != 10 {
        return false;
    }
    for (index, byte) in bytes.iter().enumerate() {
        let valid = if index == 4 || index == 7 {
            *byte == b'-'
        } else {
            byte.is_ascii_digit()
        };
        if !valid {
            return false;
        }
    }
    true
}

#[derive(Debug, Deserialize)]
struct TomlDatabase {
    format_version: u32,
    date: String,
    #[serde(default)]
    #[allow(dead_code)]
    source: Option<String>,
    #[serde(default)]
    usb: Vec<TomlUsbEntry>,
    #[serde(default)]
    flash: Vec<TomlFlashEntry>,
}

#[derive(Debug, Deserialize)]
struct TomlUsbEntry {
    vid: String,
    pid: String,
    #[serde(default)]
    chip_vendor: String,
    #[serde(default)]
    chip_model: String,
    #[serde(default)]
    brand_vendor: String,
    #[serde(default)]
    description: String,
    #[serde(default)]
    tool_version: String,
}

#[derive(Debug, Deserialize)]
struct TomlFlashEntry {
    flash_id: String,
    kind: String,
    page_size: String,
    parts: Vec<TomlFlashPart>,
}

#[derive(Debug, Deserialize)]
struct TomlFlashPart {
    ce: u32,
    part: String,
}

/// Parse and validate a ChipGenie TOML database.
///
/// The input is UTF-8 text. Schema:
/// ```toml
/// format_version = 1
/// date = "YYYY-MM-DD"
/// [[usb]]
/// vid = "058F"; pid = "*"; chip_vendor = "..."; ... # 8 columns
/// [[flash]]
/// flash_id = "98DE9493"
/// kind = "MLC"
/// page_size = "16K"
/// parts = [{ ce = 1, part = "TC58TEG6DDLTA00" }]
/// ```
pub fn parse_toml_database(text: &str) -> Result<Database, DbError> {
    let parsed: TomlDatabase =
        toml::from_str(text).map_err(|err| DbError::InvalidToml(err.to_string()))?;
    if parsed.format_version != 1 {
        return Err(DbError::UnsupportedFormatVersion(parsed.format_version));
    }
    if !is_ascii_date(parsed.date.as_bytes()) {
        return Err(DbError::InvalidDate(parsed.date));
    }
    let mut usb_entries = Vec::with_capacity(parsed.usb.len());
    for entry in parsed.usb {
        if entry.vid.trim().is_empty() || entry.pid.trim().is_empty() {
            return Err(DbError::InvalidTomlRecord(
                "USB entry is missing vid or pid".to_string(),
            ));
        }
        usb_entries.push(UsbEntry {
            vid: Cow::Owned(entry.vid),
            pid: Cow::Owned(entry.pid),
            chip_vendor: Cow::Owned(entry.chip_vendor),
            chip_model: Cow::Owned(entry.chip_model),
            brand_vendor: Cow::Owned(entry.brand_vendor),
            description_or_note: Cow::Owned(entry.description),
            tool_version: Cow::Owned(entry.tool_version),
        });
    }
    let mut flash_entries = Vec::with_capacity(parsed.flash.len());
    for entry in parsed.flash {
        let prefix = entry.flash_id.trim().to_ascii_uppercase();
        if prefix.len() != 8 || !prefix.bytes().all(|b| b.is_ascii_hexdigit()) {
            return Err(DbError::InvalidTomlRecord(format!(
                "invalid flash_id {:?} (expected 8 hex digits)",
                entry.flash_id
            )));
        }
        if !matches!(entry.kind.as_str(), "SLC" | "MLC" | "TLC" | "QLC") {
            return Err(DbError::InvalidTomlRecord(format!(
                "invalid flash kind {:?}",
                entry.kind
            )));
        }
        if entry.page_size.trim().is_empty() {
            return Err(DbError::InvalidTomlRecord(format!(
                "flash {prefix} has empty page_size"
            )));
        }
        if entry.parts.is_empty() {
            return Err(DbError::InvalidTomlRecord(format!(
                "flash {prefix} has no parts"
            )));
        }
        let mut parts = Vec::with_capacity(entry.parts.len());
        for part in entry.parts {
            if part.part.trim().is_empty() {
                return Err(DbError::InvalidTomlRecord(format!(
                    "flash {prefix} has an empty part number"
                )));
            }
            parts.push(FlashPart {
                ce_count: part.ce,
                part_number: Cow::Owned(part.part),
            });
        }
        let part_text = parts
            .iter()
            .map(|part| format!("[{}CE]{}", part.ce_count, part.part_number))
            .collect::<Vec<_>>()
            .join("#");
        let raw_line = format!("{}{}-{} {}", prefix, entry.kind, entry.page_size, part_text);
        flash_entries.push(FlashEntry {
            prefix: Cow::Owned(prefix),
            kind: Cow::Owned(entry.kind),
            page_size: Cow::Owned(entry.page_size),
            parts: Cow::Owned(parts),
            raw_line: Cow::Owned(raw_line),
        });
    }
    Ok(Database {
        header_date: Cow::Owned(parsed.date),
        usb_entries: Cow::Owned(usb_entries),
        flash_entries: Cow::Owned(flash_entries),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    const TOML_SAMPLE: &str = r#"
format_version = 1
date = "2020-01-02"
source = "test"

[[usb]]
vid = "058F"
pid = "*"
chip_vendor = "Alcor(安国)"
chip_model = "AU6989"
brand_vendor = "Generic"
description = "Flash Disk"
tool_version = "tool-1.0"

[[usb]]
vid = "058F"
pid = "6387"
chip_vendor = "Alcor"
chip_model = "AU6989SN"
brand_vendor = "Generic"
description = "Exact Device"
tool_version = "1.2"

[[flash]]
flash_id = "98DE9493"
kind = "MLC"
page_size = "16K"
parts = [{ ce = 1, part = "TC58TEG6DDLTA00" }, { ce = 2, part = "TH58TEG7DDLBA4C" }]
"#;

    #[test]
    fn parses_toml_database_and_lookups() {
        let db = parse_toml_database(TOML_SAMPLE).expect("toml db should parse");
        assert_eq!(db.header_date, "2020-01-02");
        assert_eq!(db.usb_entries.len(), 2);
        assert_eq!(db.flash_entries.len(), 1);
        assert_eq!(
            db.match_usb("058f", "6387").unwrap().chip_model,
            "AU6989SN"
        );
        assert_eq!(
            db.match_usb("058F", "9999").unwrap().chip_vendor,
            "Alcor(安国)"
        );
        let flash = db.lookup_flash("98de94937650").unwrap();
        assert_eq!(flash.prefix, "98DE9493");
        assert_eq!(flash.kind, "MLC");
        assert_eq!(flash.page_size, "16K");
        assert_eq!(flash.select_part(1).unwrap().part_number, "TC58TEG6DDLTA00");
        assert_eq!(flash.select_part(2).unwrap().part_number, "TH58TEG7DDLBA4C");
        assert_eq!(flash.select_part(4).unwrap().part_number, "TC58TEG6DDLTA00");
        assert_eq!(
            flash.raw_line,
            "98DE9493MLC-16K [1CE]TC58TEG6DDLTA00#[2CE]TH58TEG7DDLBA4C"
        );
        assert!(db.lookup_flash("DEADBEEF").is_none());
        assert!(db.lookup_flash("short").is_none());
    }

    #[test]
    fn first_exact_row_wins() {
        let text = r#"
format_version = 1
date = "2020-01-02"
[[usb]]
vid = "1111"
pid = "2222"
chip_vendor = "First"
[[usb]]
vid = "1111"
pid = "2222"
chip_vendor = "Second"
"#;
        let db = parse_toml_database(text).unwrap();
        assert_eq!(db.match_usb("1111", "2222").unwrap().chip_vendor, "First");
    }

    #[test]
    fn rejects_bad_toml_databases() {
        assert!(matches!(
            parse_toml_database("format_version = 2\ndate = \"2020-01-02\"\n"),
            Err(DbError::UnsupportedFormatVersion(2))
        ));
        assert!(matches!(
            parse_toml_database("format_version = 1\ndate = \"bad\"\n"),
            Err(DbError::InvalidDate(_))
        ));
        assert!(matches!(
            parse_toml_database(
                "format_version = 1\ndate = \"2020-01-02\"\n[[flash]]\nflash_id = \"XYZ\"\nkind = \"MLC\"\npage_size = \"16K\"\nparts = [{ ce = 1, part = \"P\" }]\n"
            ),
            Err(DbError::InvalidTomlRecord(_))
        ));
        assert!(matches!(
            parse_toml_database("not toml = [ = "),
            Err(DbError::InvalidToml(_))
        ));
    }

    #[cfg(feature = "embedded-db")]
    #[test]
    fn embedded_database_matches_runtime_parser() {
        let base_path = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../data/chips.toml");
        let extra_path = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../data/chipgenie.toml");
        let parsed = if extra_path.is_file() {
            Database::from_files(&[base_path, extra_path])
                .expect("shipped TOML databases must parse")
        } else {
            Database::from_file(&base_path).expect("shipped TOML database must parse")
        };
        assert_eq!(Database::embedded(), parsed);
    }

    #[cfg(feature = "embedded-db")]
    #[test]
    fn embedded_database_matches_shipped_data() {
        let db = Database::embedded();
        assert!(matches!(db.usb_entries, Cow::Borrowed(_)));
        assert!(matches!(db.flash_entries, Cow::Borrowed(_)));
        assert!(matches!(db.header_date, Cow::Borrowed(_)));
        assert!(db.usb_entries.len() >= 596);
        assert!(db.flash_entries.len() >= 1136);
        assert_eq!(
            db.match_usb("346D", "5678").unwrap().chip_vendor,
            "FirstChip"
        );
        assert_eq!(
            db.lookup_flash("98DE94937650")
                .unwrap()
                .select_part(1)
                .unwrap()
                .part_number,
            "TC58TEG6DDLTA00"
        );
        // The compiled-in database is UTF-8 text with decoded Chinese names.
        assert!(db
            .match_usb("058F", "*")
            .unwrap()
            .chip_vendor
            .contains("安国"));
    }

    #[test]
    fn merge_overlays_later_database_entries() {
        let base = parse_toml_database(TOML_SAMPLE).unwrap();
        let overlay = parse_toml_database(
            r#"
format_version = 1
date = "2026-12-30"
[[usb]]
vid = "058F"
pid = "6387"
chip_vendor = "AlcorOverride"
chip_model = "NEW"
[[usb]]
vid = "346D"
pid = "5678"
chip_vendor = "FirstChip"
chip_model = "FC3379/ZC3281"
"#,
        )
        .unwrap();
        let merged = base.merge(&overlay);
        assert_eq!(merged.header_date, "2026-12-30");
        assert_eq!(merged.match_usb("058F", "6387").unwrap().chip_vendor, "AlcorOverride");
        assert_eq!(merged.match_usb("346D", "5678").unwrap().chip_model, "FC3379/ZC3281");
        assert_eq!(merged.lookup_flash("98DE94937650").unwrap().kind, "MLC");
    }
}
