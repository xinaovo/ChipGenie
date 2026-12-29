#![forbid(unsafe_code)]
//! Chipsbank / CBM (209x/219x) vendor-specific probe.

use std::fmt;

use crate::bot::{Bot, BotError};
use crate::transport::UsbTransport;

/// Command 1: `E3 01 ...` (12-byte CDB, 128-byte response).
pub const CBM_CMD_E3: [u8; 12] = [0xE3, 0x01, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0];
/// Command 2: `EA 01 ... E3` (16-byte CDB, 1536-byte response).
pub const CBM_CMD_EA01: [u8; 16] = [0xEA, 0x01, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0xE3];
/// Command 3: `EA 1B 00 01 ... E3` (16-byte CDB, 4-byte response).
pub const CBM_CMD_EA1B: [u8; 16] = [
    0xEA, 0x1B, 0x00, 0x01, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0xE3,
];

/// Error from Chipsbank parsing/probing.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ChipsbankError {
    /// Underlying BOT/transport failure.
    Bot(BotError),
    /// Response shorter than required.
    ShortResponse {
        context: &'static str,
        expected: usize,
        actual: usize,
    },
    /// Stage-1 `CHIP` signature missing.
    InvalidResponse,
}

impl fmt::Display for ChipsbankError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            ChipsbankError::Bot(err) => write!(f, "{err}"),
            ChipsbankError::ShortResponse {
                context,
                expected,
                actual,
            } => write!(
                f,
                "short Chipsbank {context} response: expected at least {expected} bytes, got {actual}"
            ),
            ChipsbankError::InvalidResponse => write!(f, "invalid Chipsbank response"),
        }
    }
}

impl std::error::Error for ChipsbankError {}

impl From<BotError> for ChipsbankError {
    fn from(value: BotError) -> Self {
        ChipsbankError::Bot(value)
    }
}

/// Parsed stage-1 identity.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ChipsbankInfo {
    /// Raw model string after replacement/uppercase (before mapping).
    pub code: String,
    /// Mapped model string.
    pub model: String,
    /// 12-byte date/build string.
    pub date: String,
    /// `2095C`/`2095S`/`2096D` class flag.
    pub flag68: bool,
    /// Newer `2098A`/`2098B`/`2099*` class flag.
    pub flag74: bool,
    /// Whether call 3 (`EA 1B`) should be sent according to stage-1 model.
    pub needs_call3: bool,
}

/// Complete result of the Chipsbank probe.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ChipsbankProbe {
    /// Controller identity.
    pub info: ChipsbankInfo,
    /// Flash IDs (4 or 6 bytes each).
    pub flash_ids: Vec<Vec<u8>>,
    /// CE count.
    pub ce_count: u32,
    /// Channel factor.
    pub channel_factor: u32,
}

fn trim_ascii(bytes: &[u8]) -> String {
    let end = bytes.iter().position(|b| *b == 0).unwrap_or(bytes.len());
    let mut slice = &bytes[..end];
    while let Some((first, rest)) = slice.split_first() {
        if first.is_ascii_whitespace() {
            slice = rest;
        } else {
            break;
        }
    }
    while let Some((last, rest)) = slice.split_last() {
        if last.is_ascii_whitespace() {
            slice = rest;
        } else {
            break;
        }
    }
    String::from_utf8_lossy(slice).to_string()
}

/// Parse the 128-byte stage-1 response data.
pub fn parse_chipsbank_stage1(resp: &[u8]) -> Result<ChipsbankInfo, ChipsbankError> {
    if resp.len() < 0x1C {
        return Err(ChipsbankError::ShortResponse {
            context: "stage1",
            expected: 0x1C,
            actual: resp.len(),
        });
    }
    let a = trim_ascii(&resp[0..16]);
    let b = trim_ascii(&resp[16..28]);
    if !a.to_ascii_uppercase().starts_with("CHIP") {
        return Err(ChipsbankError::InvalidResponse);
    }
    let raw_code = if a.len() > 9 { &a[9..] } else { "" };
    let code = raw_code.replace("209X", "2090").to_uppercase();
    let mut model = code.clone();
    let mut flag68 = false;
    let mut flag74 = false;
    // Sequential mapping chain from ChipGenius (2092X cascades to 2092(V68)).
    if model == "2092X" {
        model = "2092".to_string();
    }
    if model == "2092" {
        model = "2092(V68)".to_string();
    }
    if model == "2093P" {
        model = "2093(V88)".to_string();
    }
    if model == "2093V" {
        model = "V88".to_string();
    }
    if model == "2095" {
        model = "2095(V89)/CBM2093P(V88P)".to_string();
    }
    if model == "2095C" {
        model = "2096(V96)/CBM2096P(V96P)".to_string();
        flag68 = true;
    }
    if model == "2095S" {
        model = "2096(V96)/CBM2096S(V96S)".to_string();
        flag68 = true;
    }
    if model == "2096D" {
        model = "2096T(V96T)/CBM2096PT(V96PT)".to_string();
        flag68 = true;
    }
    if model == "2098A" {
        model = "2098A(V98A)".to_string();
        flag74 = true;
    }
    if model == "2098B" {
        model = "2098(V98)/CBM2098P(V98P)".to_string();
        flag74 = true;
    }
    if model == "2099A" || model == "2099X" {
        if model == "2099X" {
            model = "2099S".to_string();
        }
        flag74 = true;
    }
    let needs_call3 = matches!(model.as_str(), "2198A" | "2198X" | "209XE" | "219XE" | "");
    Ok(ChipsbankInfo {
        code,
        model,
        date: b,
        flag68,
        flag74,
        needs_call3,
    })
}

fn map_call3_model(w: u16, date: &str, model: &str) -> String {
    let mut result = String::new();
    if (w & 0x0060) == 0x0060 {
        if matches!(date, "2012  09  10" | "2012  11  60") {
            result = "2098EB(V98EB)".to_string();
        }
    } else if (w & 0x026D) == 0x024D {
        result = match date {
            "2012  12  20" => "2098E(V98E)",
            "2013  06  06" => "2098S(V98S)",
            _ => "",
        }
        .to_string();
    } else if (w & 0x026D) == 0x022D {
        result = match date {
            "2012  12  20" | "2013  06  06" | "2013  10  15" => "2096E(V96E)",
            _ => "",
        }
        .to_string();
    } else if (w & 0x026D) == 0x026D {
        result = match date {
            "2012  12  20" | "2013  06  06" => "2093E(V88E)",
            "2014  10  10" | "2012  04  01" => "2098E(V98E)",
            _ => "",
        }
        .to_string();
    }
    if result.is_empty() {
        result = match date {
            "2017  10  01" => "2199S",
            "2015  04  27" => "2099A",
            "2015  05  12" => "2199X",
            _ => "",
        }
        .to_string();
    }
    if result.is_empty() {
        format!("{model}? - New Controller - 0x{w:04X}")
    } else {
        result
    }
}

fn valid_id(bytes: &[u8]) -> bool {
    !bytes.iter().all(|b| *b == 0) && !bytes.iter().all(|b| *b == 0xFF)
}

/// Parse a normal-old-model 128-byte response (4-byte ID or even-byte variant).
pub fn parse_chipsbank_old_flash(
    resp: &[u8],
    use_even: bool,
) -> Result<Option<Vec<u8>>, ChipsbankError> {
    if resp.len() < 7 {
        return Err(ChipsbankError::ShortResponse {
            context: "old flash",
            expected: 7,
            actual: resp.len(),
        });
    }
    let id = if use_even {
        vec![resp[0], resp[2], resp[4], resp[6]]
    } else {
        vec![resp[0], resp[1], resp[2], resp[3]]
    };
    if valid_id(&id) {
        Ok(Some(id))
    } else {
        Ok(None)
    }
}

/// Parse flag68 response: 4 blocks of 16 bytes at payload offset 0x84.
pub fn parse_chipsbank_flag68_flash(resp: &[u8]) -> Result<Vec<Vec<u8>>, ChipsbankError> {
    let needed = 0x84 + 4 * 16;
    if resp.len() < needed {
        return Err(ChipsbankError::ShortResponse {
            context: "flag68 flash",
            expected: needed,
            actual: resp.len(),
        });
    }
    let mut ids = Vec::new();
    for i in 0..4 {
        let off = 0x84 + 16 * i;
        let id = &resp[off..off + 6];
        if valid_id(id) {
            ids.push(id.to_vec());
        }
    }
    Ok(ids)
}

/// Parse flag74 response: 8 six-byte blocks at the recovered payload offsets.
pub fn parse_chipsbank_flag74_flash(resp: &[u8]) -> Result<Vec<Vec<u8>>, ChipsbankError> {
    const OFFSETS: [usize; 8] = [0x684, 0x694, 0x6A4, 0x6B4, 0x7B4, 0x7C4, 0x7D4, 0x7E4];
    if resp.len() < 0x7EA {
        return Err(ChipsbankError::ShortResponse {
            context: "flag74 flash",
            expected: 0x7EA,
            actual: resp.len(),
        });
    }
    let mut ids = Vec::new();
    for off in OFFSETS {
        let id = &resp[off..off + 6];
        if valid_id(id) {
            ids.push(id.to_vec());
        }
    }
    Ok(ids)
}

/// Execute the Chipsbank probe sequence.
pub async fn probe_chipsbank<T: UsbTransport>(
    bot: &mut Bot,
    transport: &mut T,
    ep_out: u8,
    ep_in: u8,
) -> Result<ChipsbankProbe, ChipsbankError> {
    let first = bot
        .command(transport, ep_out, ep_in, &CBM_CMD_E3, None, 0x80)
        .await?;
    let (stage1, took_call2) = if first.is_empty() {
        // In Windows SCSI_PASS_THROUGH, lpBytesReturned <= 0x50 means zero data
        // bytes followed the 0x50-byte header; under BOT `first` holds data only.
        let second = bot
            .command(transport, ep_out, ep_in, &CBM_CMD_EA01, None, 0x600)
            .await?;
        (second, true)
    } else {
        (first, false)
    };
    let mut info = parse_chipsbank_stage1(&stage1)?;

    if info.needs_call3 {
        let call3 = bot
            .command(transport, ep_out, ep_in, &CBM_CMD_EA1B, None, 4)
            .await?;
        if call3.len() >= 4 {
            let w = u16::from_le_bytes([call3[2], call3[3]]);
            info.flag74 = true;
            info.model = map_call3_model(w, &info.date, &info.model);
        }
    }

    let mut flash_ids = Vec::new();
    if info.flag74 {
        let mut cdb = [0u8; 16];
        cdb[0] = 0xEA;
        cdb[1] = 0x00;
        cdb[15] = 0xE6;
        let flash = bot
            .command(transport, ep_out, ep_in, &cdb, None, 0x800)
            .await?;
        flash_ids = parse_chipsbank_flag74_flash(&flash)?;
    } else if info.flag68 {
        let mut cdb = [0u8; 16];
        cdb[0] = 0xEA;
        cdb[1] = 0x01;
        cdb[15] = 0xE6;
        let flash = bot
            .command(transport, ep_out, ep_in, &cdb, None, 0x100)
            .await?;
        flash_ids = parse_chipsbank_flag68_flash(&flash)?;
    } else if took_call2 {
        let mut use_even = false;
        for counter in 1..=4u8 {
            let mut cdb = [0u8; 16];
            cdb[0] = 0xEA;
            cdb[1] = counter;
            cdb[15] = 0xE6;
            let resp = bot
                .command(transport, ep_out, ep_in, &cdb, None, 0x80)
                .await?;
            if counter == 1 && resp.len() >= 7 && resp[2] == resp[3] {
                use_even = true;
            }
            if let Some(id) = parse_chipsbank_old_flash(&resp, use_even)? {
                flash_ids.push(id);
            }
        }
    } else {
        let mut use_even = false;
        for counter in 1..=4u8 {
            let cdb = [0xE6, counter, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0];
            let resp = bot
                .command(transport, ep_out, ep_in, &cdb, None, 0x80)
                .await?;
            if counter == 1 && resp.len() >= 7 && resp[2] == resp[3] {
                use_even = true;
            }
            if let Some(id) = parse_chipsbank_old_flash(&resp, use_even)? {
                flash_ids.push(id);
            }
        }
    }

    let ce_count = if flash_ids.is_empty() {
        0
    } else if info.flag68 || info.flag74 {
        1
    } else {
        flash_ids.len() as u32
    };

    Ok(ChipsbankProbe {
        info,
        flash_ids,
        ce_count,
        channel_factor: 1,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn stage1(code: &str, date: &str) -> Vec<u8> {
        let mut data = vec![0u8; 128];
        let a = format!("CHIP     {code}");
        data[..a.len().min(16)].copy_from_slice(&a.as_bytes()[..a.len().min(16)]);
        let b = date.as_bytes();
        data[16..16 + b.len().min(12)].copy_from_slice(&b[..b.len().min(12)]);
        data
    }

    #[test]
    fn parses_stage1_models_and_flags() {
        let info = parse_chipsbank_stage1(&stage1("2095C", "2012  09  10")).unwrap();
        assert_eq!(info.code, "2095C");
        assert_eq!(info.model, "2096(V96)/CBM2096P(V96P)");
        assert!(info.flag68);
        assert!(!info.flag74);

        let info2 = parse_chipsbank_stage1(&stage1("2098A", "2012  09  10")).unwrap();
        assert_eq!(info2.model, "2098A(V98A)");
        assert!(info2.flag74);
        assert!(!info2.needs_call3);

        let empty = parse_chipsbank_stage1(&[0u8; 32]);
        assert_eq!(empty, Err(ChipsbankError::InvalidResponse));

        // Captured from hardware: 1E3D:2093 (Chipsbank CBM2093p).
        let cbm2093p = [
            0x43, 0x68, 0x69, 0x70, 0x73, 0x42, 0x61, 0x6e, 0x6b, 0x32, 0x30, 0x39, 0x33, 0x70,
            0x20, 0x20, 0x32, 0x30, 0x30, 0x39, 0x20, 0x20, 0x30, 0x33, 0x20, 0x20, 0x32, 0x38,
            0x20, 0x20, 0x20, 0x20,
        ];
        let hw = parse_chipsbank_stage1(&cbm2093p).unwrap();
        assert_eq!(hw.code, "2093P");
        assert_eq!(hw.model, "2093(V88)");
        assert_eq!(hw.date, "2009  03  28");
        assert!(!hw.flag68);
        assert!(!hw.flag74);
        assert!(!hw.needs_call3);
    }

    #[test]
    fn maps_call3_models_and_parses_flash_formats() {
        assert_eq!(map_call3_model(0x0060, "2012  09  10", ""), "2098EB(V98EB)");
        assert_eq!(map_call3_model(0x024D, "2013  06  06", ""), "2098S(V98S)");
        assert_eq!(map_call3_model(0x0000, "2017  10  01", ""), "2199S");

        let mut old = vec![0u8; 128];
        old[..4].copy_from_slice(&[0x2C, 0x64, 0x44, 0xB3]);
        assert_eq!(
            parse_chipsbank_old_flash(&old, false).unwrap(),
            Some(vec![0x2C, 0x64, 0x44, 0xB3])
        );
        old[..7].copy_from_slice(&[0x2C, 0x11, 0x64, 0x22, 0x44, 0x33, 0xB3]);
        assert_eq!(
            parse_chipsbank_old_flash(&old, true).unwrap(),
            Some(vec![0x2C, 0x64, 0x44, 0xB3])
        );
    }
}
