#![forbid(unsafe_code)]
//! FirstChip (FC1178/FC1179/ZC3270) vendor-specific SCSI probe.
//!
//! Recovered from ChipGenius's FirstChip probe routine (`0x4bd8ae`):
//! 1. `F1 01 00 ... 00 A0` (16-byte CDB, 512 bytes IN) — signature at
//!    `resp[0x20..0x24]` == `[0x1A, 0x2B, 0x3C, 0x4D]`, model string at
//!    `resp[0x28..0x38]`.
//! 2. `F1 00 00 ... 00 A1` (16-byte CDB, 512 bytes IN) — flash IDs at stride
//!    `0x10` (`resp[0x10*i .. 0x10*i+4]`).

use std::fmt;

use crate::bot::{Bot, BotError};
use crate::transport::UsbTransport;

/// Command 1: identify FirstChip controller (16-byte CDB, 512 bytes IN).
pub const FIRSTCHIP_CMD_INFO: [u8; 16] = [
    0xF1, 0x01, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0xA0,
];
/// Command 2: read FirstChip flash IDs (16-byte CDB, 512 bytes IN).
pub const FIRSTCHIP_CMD_FLASH: [u8; 16] = [
    0xF1, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0xA1,
];
/// Both FirstChip commands transfer 512 bytes IN.
pub const FIRSTCHIP_RESPONSE_LEN: usize = 512;
/// Magic signature at offset `0x20` of command 1 response.
pub const FIRSTCHIP_SIGNATURE: [u8; 4] = [0x1A, 0x2B, 0x3C, 0x4D];

/// Error from FirstChip parsing or probing.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum FirstChipError {
    /// Underlying BOT/transport failure.
    Bot(BotError),
    /// Response shorter than required.
    ShortResponse {
        context: &'static str,
        expected: usize,
        actual: usize,
    },
    /// Signature bytes at offset `0x20..0x24` did not match `1A 2B 3C 4D`.
    InvalidSignature,
}

impl fmt::Display for FirstChipError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            FirstChipError::Bot(err) => write!(f, "{err}"),
            FirstChipError::ShortResponse {
                context,
                expected,
                actual,
            } => write!(
                f,
                "short FirstChip {context} response: expected at least {expected} bytes, got {actual}"
            ),
            FirstChipError::InvalidSignature => {
                write!(f, "invalid FirstChip controller signature")
            }
        }
    }
}

impl std::error::Error for FirstChipError {}

impl From<BotError> for FirstChipError {
    fn from(value: BotError) -> Self {
        FirstChipError::Bot(value)
    }
}

/// Parsed FirstChip controller identity.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FirstChipInfo {
    /// Raw ASCII model tag from offset `0x28..0x38`.
    pub raw_tag: String,
    /// Mapped controller part name.
    pub controller_part: String,
}

/// Complete result of the FirstChip probe.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FirstChipProbe {
    /// Controller identity.
    pub info: FirstChipInfo,
    /// Valid 4-byte flash IDs.
    pub flash_ids: Vec<Vec<u8>>,
    /// Number of matching CE slots.
    pub ce_count: u32,
    /// Channel factor (1 = single, 2 = dual).
    pub channel_factor: u32,
}

fn trim_at_nul(bytes: &[u8]) -> String {
    let end = bytes.iter().position(|b| *b == 0).unwrap_or(bytes.len());
    String::from_utf8_lossy(&bytes[..end]).trim().to_string()
}

/// Parse FirstChip command 1's 512-byte response.
pub fn parse_firstchip_info_response(resp: &[u8]) -> Result<FirstChipInfo, FirstChipError> {
    if resp.len() < 0x38 {
        return Err(FirstChipError::ShortResponse {
            context: "info",
            expected: 0x38,
            actual: resp.len(),
        });
    }
    if resp[0x20..0x24] != FIRSTCHIP_SIGNATURE {
        return Err(FirstChipError::InvalidSignature);
    }
    let raw_tag = trim_at_nul(&resp[0x28..0x38]);
    let controller_part = map_firstchip_model(&raw_tag);
    Ok(FirstChipInfo {
        raw_tag,
        controller_part,
    })
}

fn map_firstchip_model(tag: &str) -> String {
    if tag.starts_with("chip") {
        let variant = tag.get(4..5).unwrap_or("");
        let year = tag.get(6..10).unwrap_or("");
        if variant == "X" {
            return "FC1178E".to_string();
        }
        if variant == "Y" {
            return match year {
                "2016" => "FC1178BC".to_string(),
                "2017" => "FC1179".to_string(),
                _ => format!("FirstChip({tag})"),
            };
        }
    } else if tag.starts_with("zerochip") {
        let year = tag.get(9..13).unwrap_or("");
        if year == "2018" {
            return "ZC3270".to_string();
        }
        return format!("ZeroChip({tag})");
    }
    if tag.is_empty() {
        "Unknown".to_string()
    } else {
        tag.to_string()
    }
}

/// Parse FirstChip command 2's 512-byte flash response.
pub fn parse_firstchip_flash_response(
    resp: &[u8],
) -> Result<(Vec<Vec<u8>>, u32, u32), FirstChipError> {
    if resp.len() < 0x80 {
        return Err(FirstChipError::ShortResponse {
            context: "flash",
            expected: 0x80,
            actual: resp.len(),
        });
    }
    let mut ids = Vec::new();
    let mut valid_slots = Vec::new();
    for slot in 0..8usize {
        let base = slot * 0x10;
        let id = &resp[base..base + 4];
        let all_zero = id.iter().all(|b| *b == 0x00);
        let all_ff = id.iter().all(|b| *b == 0xFF);
        if !all_zero && !all_ff {
            valid_slots.push([id[0], id[1], id[2], id[3]]);
            let candidate = id.to_vec();
            if !ids.contains(&candidate) {
                ids.push(candidate);
            }
        }
    }
    let ce_count = valid_slots.len() as u32;
    Ok((ids, ce_count, 1))
}

/// Execute the FirstChip probe sequence.
pub async fn probe_firstchip<T: UsbTransport>(
    bot: &mut Bot,
    transport: &mut T,
    ep_out: u8,
    ep_in: u8,
) -> Result<FirstChipProbe, FirstChipError> {
    let info_resp = bot
        .command(
            transport,
            ep_out,
            ep_in,
            &FIRSTCHIP_CMD_INFO,
            None,
            FIRSTCHIP_RESPONSE_LEN,
        )
        .await?;
    let info = parse_firstchip_info_response(&info_resp)?;

    let flash_resp = bot
        .command(
            transport,
            ep_out,
            ep_in,
            &FIRSTCHIP_CMD_FLASH,
            None,
            FIRSTCHIP_RESPONSE_LEN,
        )
        .await?;
    let (flash_ids, ce_count, channel_factor) = parse_firstchip_flash_response(&flash_resp)?;

    Ok(FirstChipProbe {
        info,
        flash_ids,
        ce_count,
        channel_factor,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn info_resp(tag: &str) -> Vec<u8> {
        let mut resp = vec![0u8; FIRSTCHIP_RESPONSE_LEN];
        resp[0x20..0x24].copy_from_slice(&FIRSTCHIP_SIGNATURE);
        let bytes = tag.as_bytes();
        resp[0x28..0x28 + bytes.len().min(16)].copy_from_slice(&bytes[..bytes.len().min(16)]);
        resp
    }

    #[test]
    fn parses_firstchip_models_and_signature() {
        assert_eq!(
            parse_firstchip_info_response(&info_resp("chipX_2015"))
                .unwrap()
                .controller_part,
            "FC1178E"
        );
        assert_eq!(
            parse_firstchip_info_response(&info_resp("chipY_2016"))
                .unwrap()
                .controller_part,
            "FC1178BC"
        );
        assert_eq!(
            parse_firstchip_info_response(&info_resp("chipY_2017"))
                .unwrap()
                .controller_part,
            "FC1179"
        );
        assert_eq!(
            parse_firstchip_info_response(&info_resp("zerochip_2018"))
                .unwrap()
                .controller_part,
            "ZC3270"
        );
        assert_eq!(
            parse_firstchip_info_response(&[0u8; FIRSTCHIP_RESPONSE_LEN]),
            Err(FirstChipError::InvalidSignature)
        );
    }

    #[test]
    fn parses_firstchip_flash_slots_and_dedups() {
        let mut resp = vec![0u8; FIRSTCHIP_RESPONSE_LEN];
        resp[0x10..0x14].copy_from_slice(&[0x98, 0xDE, 0x94, 0x93]);
        resp[0x20..0x24].copy_from_slice(&[0x98, 0xDE, 0x94, 0x93]);
        resp[0x30..0x34].copy_from_slice(&[0xFF; 4]);
        let (ids, ce, ch) = parse_firstchip_flash_response(&resp).unwrap();
        assert_eq!(ids, vec![vec![0x98, 0xDE, 0x94, 0x93]]);
        assert_eq!(ce, 2);
        assert_eq!(ch, 1);
    }
}
