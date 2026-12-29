#![forbid(unsafe_code)]
//! SiliconGo / Yeestor (UD68xx/YS8231/DM823x) vendor-specific SCSI probe.
//!
//! Recovered from ChipGenius (`0x483a1a`):
//! 1. `A1 00 ...` (16-byte CDB, `0x24` bytes IN) — ASCII bootcode/firmware
//!    signature matched against ChipGenius's controller table.
//! 2. `A5 <idx> 00 00 01 ...` (12-byte CDB, `0x20` bytes IN) — 6-byte flash ID
//!    at offset `0..6`.

use std::fmt;

use crate::bot::{Bot, BotError};
use crate::transport::UsbTransport;

/// Command 1: identify SiliconGo/Yeestor controller (16-byte CDB, 36 bytes IN).
pub const SILICONGO_CMD_ID: [u8; 16] = [
    0xA1, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0,
];
/// Command 2 template: read flash ID (12-byte CDB, 32 bytes IN); CDB[1] = CE index.
pub const SILICONGO_CMD_FLASH_PREFIX: [u8; 12] = [0xA5, 0, 0, 0, 0x01, 0, 0, 0, 0, 0, 0, 0];
/// Length of command 1 response.
pub const SILICONGO_INFO_LEN: usize = 0x24;
/// Length of command 2 response.
pub const SILICONGO_FLASH_LEN: usize = 0x20;

/// Error from SiliconGo parsing or probing.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SiliconGoError {
    /// Underlying BOT/transport failure.
    Bot(BotError),
    /// Response shorter than required.
    ShortResponse {
        context: &'static str,
        expected: usize,
        actual: usize,
    },
    /// Response did not match any known SiliconGo/Yeestor signature.
    InvalidResponse,
}

impl fmt::Display for SiliconGoError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            SiliconGoError::Bot(err) => write!(f, "{err}"),
            SiliconGoError::ShortResponse {
                context,
                expected,
                actual,
            } => write!(
                f,
                "short SiliconGo {context} response: expected at least {expected} bytes, got {actual}"
            ),
            SiliconGoError::InvalidResponse => write!(f, "invalid SiliconGo controller response"),
        }
    }
}

impl std::error::Error for SiliconGoError {}

impl From<BotError> for SiliconGoError {
    fn from(value: BotError) -> Self {
        SiliconGoError::Bot(value)
    }
}

/// Complete result of the SiliconGo/Yeestor probe.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SiliconGoProbe {
    /// Mapped controller model name (e.g. `DM8233`, `YS8231`, `UD6816`).
    pub controller_part: String,
    /// Raw ASCII signature returned by command 1.
    pub raw_signature: String,
    /// Valid 6-byte flash IDs.
    pub flash_ids: Vec<Vec<u8>>,
    /// Number of valid CE slots.
    pub ce_count: u32,
    /// Channel factor.
    pub channel_factor: u32,
}

fn trim_at_nul(bytes: &[u8]) -> String {
    let end = bytes.iter().position(|b| *b == 0).unwrap_or(bytes.len());
    String::from_utf8_lossy(&bytes[..end]).trim().to_string()
}

/// Parse SiliconGo command 1's 36-byte response into a controller model name.
pub fn parse_silicongo_info_response(resp: &[u8]) -> Result<(String, String), SiliconGoError> {
    if resp.len() < 8 {
        return Err(SiliconGoError::ShortResponse {
            context: "info",
            expected: 8,
            actual: resp.len(),
        });
    }
    let raw = trim_at_nul(&resp[..resp.len().min(SILICONGO_INFO_LEN)]);
    let model = if raw.contains("UD6809") || raw.contains("20090420") || raw.contains("20080630") {
        "UD6809"
    } else if raw.contains("UD6810V3") || raw.contains("201003") {
        "UD6810V3"
    } else if raw.contains("UD6810V2") {
        "UD6810V2"
    } else if raw.contains("UD6810") || raw.contains("20090501") {
        "UD6810"
    } else if raw.contains("UD6816VE") {
        "UD6816VE"
    } else if raw.contains("UD6816V3") || raw.contains("6816PAV3") || raw.contains("20100706") {
        "UD6816V3"
    } else if raw.contains("UD6816V2") || raw.contains("20100130") {
        "UD6816V2"
    } else if raw.contains("UD6816") || raw.contains("P831-AP") || raw.contains("20100127") {
        "UD6816"
    } else if raw.contains("UD139") || raw.contains("931-") || raw.contains("3DE-AP") {
        "UD139"
    } else if raw.contains("YS8231") || raw.contains("2280EE") || raw.contains("3010EE") {
        "YS8231"
    } else if raw.contains("DM8233") || raw.contains("SG5081") {
        "DM8233"
    } else if raw.contains("DM8235") || raw.contains("SG1581AA") || raw.contains("SGOFEZBB") {
        "DM8235"
    } else if raw.contains("SGUSBKey") || raw.contains("MFIAA") {
        "SGUSBKey"
    } else if raw.contains("SiliconGo") || raw.contains("SGFREEDOM") {
        "SiliconGo"
    } else {
        return Err(SiliconGoError::InvalidResponse);
    };
    Ok((model.to_string(), raw))
}

/// Parse SiliconGo command 2's 32-byte flash response (first 6 bytes).
pub fn parse_silicongo_flash_response(resp: &[u8]) -> Result<Option<Vec<u8>>, SiliconGoError> {
    if resp.len() < 6 {
        return Err(SiliconGoError::ShortResponse {
            context: "flash",
            expected: 6,
            actual: resp.len(),
        });
    }
    let id = &resp[..6];
    if id.iter().all(|b| *b == 0x00) || id.iter().all(|b| *b == 0xFF) {
        return Ok(None);
    }
    Ok(Some(id.to_vec()))
}

/// Execute the SiliconGo / Yeestor probe sequence.
pub async fn probe_silicongo<T: UsbTransport>(
    bot: &mut Bot,
    transport: &mut T,
    ep_out: u8,
    ep_in: u8,
) -> Result<SiliconGoProbe, SiliconGoError> {
    let info_resp = bot
        .command(
            transport,
            ep_out,
            ep_in,
            &SILICONGO_CMD_ID,
            None,
            SILICONGO_INFO_LEN,
        )
        .await?;
    let (controller_part, raw_signature) = parse_silicongo_info_response(&info_resp)?;

    let mut flash_ids = Vec::new();
    let mut valid_count = 0u32;
    for ce in 0..4u8 {
        let mut cdb = SILICONGO_CMD_FLASH_PREFIX;
        cdb[1] = ce;
        match bot
            .command(transport, ep_out, ep_in, &cdb, None, SILICONGO_FLASH_LEN)
            .await
        {
            Ok(resp) => {
                if let Some(id) = parse_silicongo_flash_response(&resp)? {
                    valid_count += 1;
                    if !flash_ids.contains(&id) {
                        flash_ids.push(id);
                    }
                }
            }
            Err(_) => break,
        }
    }

    Ok(SiliconGoProbe {
        controller_part,
        raw_signature,
        flash_ids,
        ce_count: valid_count,
        channel_factor: 1,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_silicongo_signatures() {
        assert_eq!(
            parse_silicongo_info_response(b"SG5081  CODE\0\0\0\0")
                .unwrap()
                .0,
            "DM8233"
        );
        assert_eq!(
            parse_silicongo_info_response(b"SGOFEZBB 20141219V2.53")
                .unwrap()
                .0,
            "DM8235"
        );
        assert_eq!(
            parse_silicongo_info_response(b"HGFEDCBAUD6810V1")
                .unwrap()
                .0,
            "UD6810"
        );
        assert_eq!(
            parse_silicongo_info_response(b"NOT_SILICONGO_DATA"),
            Err(SiliconGoError::InvalidResponse)
        );
    }
}
