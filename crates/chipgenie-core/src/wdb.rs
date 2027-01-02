#![forbid(unsafe_code)]
//! Clean-room converter for legacy ChipGenius `Chips.wdb` files into
//! ChipGenie's UTF-8 TOML database format.
//!
//! ChipGenie does not distribute `Chips.wdb` or any database derived from it.
//! Users provide their own copy of `Chips.wdb`, which this module validates,
//! decrypts, decodes from GBK to UTF-8 via `encoding_rs`, and emits as UTF-8
//! TOML (`format_version = 1`).
//!
//! Legacy format:
//! - bytes `0..2`: `FF FE`
//! - bytes `2..12`: ASCII date `YYYY-MM-DD`
//! - bytes `12..14`: CRLF (`0D 0A`)
//! - bytes `14..16`: `"WR"`
//! - bytes `16..`: XOR-encrypted (key `19 86 10 18`) GBK text, CRLF lines:
//!   - lines containing `\t`: 8-column USB device table (column 6 URL ignored)
//!   - lines without `\t` and length > 11: flash-ID table

use std::fmt;

use encoding_rs::GBK;

use crate::database::{parse_toml_database, Database, DbError};

const XOR_KEY: [u8; 4] = [0x19, 0x86, 0x10, 0x18];
const ALLOWED_KINDS: [&str; 4] = ["SLC", "MLC", "TLC", "QLC"];

/// Error produced while validating or converting a legacy `Chips.wdb` buffer.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum WdbError {
    /// File is shorter than the 16-byte header.
    TooShort(usize),
    /// Missing `FF FE` BOM at offset 0.
    InvalidBom,
    /// Date header is not valid ASCII `YYYY-MM-DD`.
    InvalidDate(String),
    /// Missing CRLF after date header at offset 12.
    MissingHeaderCrlf,
    /// Missing `"WR"` magic at offset 14.
    InvalidMagic,
    /// Decrypted payload is not valid GBK text.
    InvalidGbk,
    /// Generated TOML failed validation.
    InvalidOutput(DbError),
}

impl fmt::Display for WdbError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            WdbError::TooShort(len) => {
                write!(f, "Chips.wdb is too short ({len} bytes, expected at least 16)")
            }
            WdbError::InvalidBom => write!(f, "invalid Chips.wdb header: missing FF FE BOM"),
            WdbError::InvalidDate(date) => {
                write!(f, "invalid Chips.wdb date {date:?} (expected YYYY-MM-DD)")
            }
            WdbError::MissingHeaderCrlf => {
                write!(f, "invalid Chips.wdb header: missing CRLF after date")
            }
            WdbError::InvalidMagic => {
                write!(f, "invalid Chips.wdb header: missing WR magic at offset 14")
            }
            WdbError::InvalidGbk => {
                write!(f, "Chips.wdb payload is not valid GBK text")
            }
            WdbError::InvalidOutput(err) => {
                write!(f, "converted TOML failed validation: {err}")
            }
        }
    }
}

impl std::error::Error for WdbError {}

/// Summary metadata produced when converting a `Chips.wdb` file.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WdbConversionStats {
    /// Database date header (`YYYY-MM-DD`).
    pub date: String,
    /// Number of converted USB device entries.
    pub usb_count: usize,
    /// Number of converted flash-ID entries.
    pub flash_count: usize,
    /// Skipped lines recorded as `(1-based line number, reason)`.
    pub skipped: Vec<(usize, String)>,
}

/// Result of converting a `Chips.wdb` buffer to UTF-8 TOML.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WdbConversion {
    /// Canonical UTF-8 TOML database text (`format_version = 1`).
    pub toml: String,
    /// Conversion statistics and skipped-line warnings.
    pub stats: WdbConversionStats,
}

fn is_ascii_date(bytes: &[u8]) -> bool {
    bytes.len() == 10
        && bytes.iter().enumerate().all(|(i, b)| {
            if i == 4 || i == 7 {
                *b == b'-'
            } else {
                b.is_ascii_digit()
            }
        })
}

fn toml_quote(value: &str) -> String {
    let mut out = String::with_capacity(value.len() + 2);
    out.push('"');
    for ch in value.chars() {
        let code = ch as u32;
        match ch {
            '\\' => out.push_str("\\\\"),
            '"' => out.push_str("\\\""),
            '\u{0008}' => out.push_str("\\b"),
            '\t' => out.push_str("\\t"),
            '\n' => out.push_str("\\n"),
            '\u{000C}' => out.push_str("\\f"),
            '\r' => out.push_str("\\r"),
            _ if code < 0x20 || code == 0x7F => {
                out.push_str(&format!("\\u{code:04X}"));
            }
            _ => out.push(ch),
        }
    }
    out.push('"');
    out
}

type ParsedFlashRow = (String, String, String, Vec<(u32, String)>);

fn parse_flash_line(line: &str) -> Option<ParsedFlashRow> {
    if line.chars().count() <= 11 {
        return None;
    }
    let mut chars = line.char_indices();
    let eighth_end = chars.nth(8).map(|(idx, _)| idx)?;
    let prefix = &line[..eighth_end];
    if prefix.len() != 8 || !prefix.bytes().all(|b| b.is_ascii_hexdigit()) {
        return None;
    }
    let rest = &line[eighth_end..];
    let split_at = rest.find(char::is_whitespace)?;
    let metadata = &rest[..split_at];
    let part_text = rest[split_at..].trim_start();
    if part_text.is_empty() {
        return None;
    }
    let (kind, page_size) = metadata.split_once('-')?;
    if !ALLOWED_KINDS.contains(&kind) || page_size.is_empty() {
        return None;
    }
    let mut parts = Vec::new();
    for raw in part_text.split('#') {
        let mut seg = raw.trim();
        if let Some(stripped) = seg.strip_prefix('?') {
            seg = stripped.trim();
        }
        let Some(after_open) = seg.strip_prefix('[') else {
            continue;
        };
        let Some(close) = after_open.find(']') else {
            continue;
        };
        let inside = &after_open[..close];
        let upper = inside.to_ascii_uppercase();
        if !upper.ends_with("CE") {
            continue;
        }
        let ce_text = inside[..inside.len() - 2].trim();
        let Ok(ce) = ce_text.parse::<u32>() else {
            continue;
        };
        let part = after_open[close + 1..].trim();
        if part.is_empty() {
            continue;
        }
        parts.push((ce, part.to_string()));
    }
    if parts.is_empty() {
        return None;
    }
    Some((
        prefix.to_ascii_uppercase(),
        kind.to_string(),
        page_size.to_string(),
        parts,
    ))
}

fn render_toml(date: &str, usb_rows: &[Vec<&str>], flash_rows: &[ParsedFlashRow]) -> String {
    let mut lines = Vec::with_capacity(usb_rows.len() * 9 + flash_rows.len() * 6 + 10);
    lines.push("# ChipGenie database (TOML).".to_string());
    lines.push("# Generated from a user-supplied ChipGenius Chips.wdb.".to_string());
    lines.push("# The original Chips.wdb binary is not distributed with ChipGenie.".to_string());
    lines.push("format_version = 1".to_string());
    lines.push(format!("date = {}", toml_quote(date)));
    lines.push("source = \"ChipGenius Chips.wdb (converted)\"".to_string());
    lines.push(String::new());
    lines.push(
        "# USB VID/PID device table (column 6 tool URL from the legacy database is ignored)."
            .to_string(),
    );

    const USB_FIELDS: [(usize, &str); 7] = [
        (0, "vid"),
        (1, "pid"),
        (2, "chip_vendor"),
        (3, "chip_model"),
        (4, "brand_vendor"),
        (5, "description"),
        (7, "tool_version"),
    ];
    for row in usb_rows {
        lines.push("[[usb]]".to_string());
        for (col, field) in USB_FIELDS {
            lines.push(format!("{field} = {}", toml_quote(row[col])));
        }
        lines.push(String::new());
    }

    lines.push("# Flash ID mapping table.".to_string());
    for (prefix, kind, page_size, parts) in flash_rows {
        lines.push("[[flash]]".to_string());
        lines.push(format!("flash_id = {}", toml_quote(prefix)));
        lines.push(format!("kind = {}", toml_quote(kind)));
        lines.push(format!("page_size = {}", toml_quote(page_size)));
        let parts_text = parts
            .iter()
            .map(|(ce, part)| format!("{{ ce = {ce}, part = {} }}", toml_quote(part)))
            .collect::<Vec<_>>()
            .join(", ");
        lines.push(format!("parts = [{parts_text}]"));
        lines.push(String::new());
    }

    lines.join("\n")
}

/// Convert raw `Chips.wdb` bytes into validated UTF-8 TOML and conversion stats.
pub fn convert_wdb_bytes(data: &[u8]) -> Result<WdbConversion, WdbError> {
    if data.len() < 16 {
        return Err(WdbError::TooShort(data.len()));
    }
    if data[0..2] != [0xFF, 0xFE] {
        return Err(WdbError::InvalidBom);
    }
    let date_bytes = &data[2..12];
    if !is_ascii_date(date_bytes) {
        let lossy = String::from_utf8_lossy(date_bytes).into_owned();
        return Err(WdbError::InvalidDate(lossy));
    }
    let date = std::str::from_utf8(date_bytes)
        .map_err(|_| WdbError::InvalidDate(String::from_utf8_lossy(date_bytes).into_owned()))?
        .to_string();
    if data[12..14] != *b"\r\n" {
        return Err(WdbError::MissingHeaderCrlf);
    }
    if data[14..16] != *b"WR" {
        return Err(WdbError::InvalidMagic);
    }

    let mut plain: Vec<u8> = data[16..]
        .iter()
        .enumerate()
        .map(|(i, b)| b ^ XOR_KEY[i % 4])
        .collect();
    while plain.last() == Some(&0) {
        plain.pop();
    }

    let text = GBK
        .decode_without_bom_handling_and_without_replacement(&plain)
        .ok_or(WdbError::InvalidGbk)?;

    let mut usb_rows: Vec<Vec<&str>> = Vec::new();
    let mut flash_rows = Vec::new();
    let mut skipped = Vec::new();
    for (idx, line) in text.split("\r\n").enumerate() {
        let line_no = idx + 1;
        if line.is_empty() {
            continue;
        }
        if line.contains('\t') {
            let cols: Vec<&str> = line.split('\t').collect();
            if cols.len() != 8 {
                skipped.push((line_no, format!("USB row has {} columns", cols.len())));
                continue;
            }
            usb_rows.push(cols);
        } else if line.chars().count() > 11 {
            match parse_flash_line(line) {
                Some(parsed) => flash_rows.push(parsed),
                None => skipped.push((line_no, "unparseable flash row".to_string())),
            }
        }
    }

    let toml = render_toml(&date, &usb_rows, &flash_rows);
    // Validate the generated TOML round-trips cleanly through our parser.
    parse_toml_database(&toml).map_err(WdbError::InvalidOutput)?;

    Ok(WdbConversion {
        toml,
        stats: WdbConversionStats {
            date,
            usb_count: usb_rows.len(),
            flash_count: flash_rows.len(),
            skipped,
        },
    })
}

/// Convert raw `Chips.wdb` bytes directly into a UTF-8 TOML string.
pub fn convert_wdb_to_toml(data: &[u8]) -> Result<String, WdbError> {
    convert_wdb_bytes(data).map(|c| c.toml)
}

/// Convert raw `Chips.wdb` bytes directly into a parsed [`Database`].
pub fn convert_wdb_to_database(data: &[u8]) -> Result<(Database, WdbConversionStats), WdbError> {
    let converted = convert_wdb_bytes(data)?;
    let db = parse_toml_database(&converted.toml).map_err(WdbError::InvalidOutput)?;
    Ok((db, converted.stats))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn encode_synthetic_wdb(date: &str, payload_gbk: &[u8]) -> Vec<u8> {
        let mut out = Vec::with_capacity(16 + payload_gbk.len());
        out.extend_from_slice(&[0xFF, 0xFE]);
        out.extend_from_slice(date.as_bytes());
        out.extend_from_slice(b"\r\nWR");
        for (i, b) in payload_gbk.iter().enumerate() {
            out.push(b ^ XOR_KEY[i % 4]);
        }
        out
    }

    #[test]
    fn converts_synthetic_wdb_with_gbk_text_and_ignores_tool_url() {
        let raw_text = concat!(
            "058F\t*\tAlcor(安国)\tAU6989\tGeneric\tFlash Disk\thttp://example.invalid/tool\t2.0\r\n",
            "98DE9493MLC-16K [1CE]TC58TEG6DDLTA00#?[2CE]TH58TEG7DDLBA4C\r\n",
            "BAD\tROW\tONLY\r\n",
            "ZZZZZZZZMLC-16K [1CE]INVALID\r\n",
        );
        let (encoded, _, had_errors) = GBK.encode(raw_text);
        assert!(!had_errors);
        let mut payload = encoded.into_owned();
        payload.extend_from_slice(&[0x00, 0x00]); // trailing NUL padding

        let wdb = encode_synthetic_wdb("2025-06-15", &payload);
        let (db, stats) = convert_wdb_to_database(&wdb).unwrap();

        assert_eq!(stats.date, "2025-06-15");
        assert_eq!(stats.usb_count, 1);
        assert_eq!(stats.flash_count, 1);
        assert_eq!(stats.skipped.len(), 2);

        let usb = db.match_usb("058F", "6387").unwrap();
        assert_eq!(usb.chip_vendor, "Alcor(安国)");
        assert_eq!(usb.chip_model, "AU6989");
        assert_eq!(usb.tool_version, "2.0");

        let flash = db.lookup_flash("98DE94937650").unwrap();
        assert_eq!(flash.kind, "MLC");
        assert_eq!(flash.page_size, "16K");
        assert_eq!(flash.select_part(1).unwrap().part_number, "TC58TEG6DDLTA00");
        assert_eq!(flash.select_part(2).unwrap().part_number, "TH58TEG7DDLBA4C");

        let toml = convert_wdb_to_toml(&wdb).unwrap();
        assert!(!toml.contains("example.invalid"));
        assert!(toml.contains("format_version = 1"));
    }

    #[test]
    fn rejects_invalid_wdb_headers_and_encoding() {
        assert_eq!(convert_wdb_bytes(&[0u8; 8]), Err(WdbError::TooShort(8)));

        let mut bad_bom = encode_synthetic_wdb("2025-01-01", b"");
        bad_bom[0] = 0x00;
        assert_eq!(convert_wdb_bytes(&bad_bom), Err(WdbError::InvalidBom));

        let bad_date = encode_synthetic_wdb("2025/01/01", b"");
        assert!(matches!(
            convert_wdb_bytes(&bad_date),
            Err(WdbError::InvalidDate(_))
        ));

        let mut bad_crlf = encode_synthetic_wdb("2025-01-01", b"");
        bad_crlf[12] = b'\n';
        assert_eq!(
            convert_wdb_bytes(&bad_crlf),
            Err(WdbError::MissingHeaderCrlf)
        );

        let mut bad_magic = encode_synthetic_wdb("2025-01-01", b"");
        bad_magic[14] = b'X';
        assert_eq!(convert_wdb_bytes(&bad_magic), Err(WdbError::InvalidMagic));

        // 0xFF is not valid GBK.
        let bad_gbk = encode_synthetic_wdb("2025-01-01", &[0xFF, 0xFF]);
        assert_eq!(convert_wdb_bytes(&bad_gbk), Err(WdbError::InvalidGbk));
    }
}
