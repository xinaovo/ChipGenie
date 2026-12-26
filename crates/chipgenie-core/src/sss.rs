#![forbid(unsafe_code)]
//! Solid State System / Toshiba (SSS667x / TC58NC...) vendor-specific probe.

use std::fmt;

use crate::bot::{Bot, BotError};
use crate::transport::UsbTransport;

/// Vendor inquiry CDB (12 bytes, 16-byte response).
pub const SSS_CMD_INQUIRY: [u8; 12] = [0xFF, 0x02, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0];
/// Flash/CID read CDB template (12 bytes, 512-byte response); CDB[1] is 7 (retry 3).
pub const SSS_CMD_FLASH_PREFIX: [u8; 12] = [0xFF, 0x07, 0x68, 0, 0, 0, 0, 0, 0, 0, 0, 0];
/// Reset/retry command 1: `FF 2D`.
pub const SSS_CMD_RESET_2D: [u8; 12] = [0xFF, 0x2D, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0];
/// Reset/retry command 2: `FF 08 FF 01`.
pub const SSS_CMD_RESET_0801: [u8; 12] = [0xFF, 0x08, 0xFF, 0x01, 0, 0, 0, 0, 0, 0, 0, 0];
/// Post-retry command: `FF 2B`.
pub const SSS_CMD_POST_2B: [u8; 12] = [0xFF, 0x2B, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0];
/// Post-retry command: `FF 1D`.
pub const SSS_CMD_POST_1D: [u8; 12] = [0xFF, 0x1D, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0];

/// Error from SSS parsing/probing.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SssError {
    /// Underlying BOT/transport failure.
    Bot(BotError),
    /// Response shorter than required.
    ShortResponse {
        context: &'static str,
        expected: usize,
        actual: usize,
    },
    /// No valid flash ID in the CID response.
    InvalidResponse,
}

impl fmt::Display for SssError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            SssError::Bot(err) => write!(f, "{err}"),
            SssError::ShortResponse {
                context,
                expected,
                actual,
            } => write!(
                f,
                "short SSS {context} response: expected at least {expected} bytes, got {actual}"
            ),
            SssError::InvalidResponse => write!(f, "invalid SSS response"),
        }
    }
}

impl std::error::Error for SssError {}

impl From<BotError> for SssError {
    fn from(value: BotError) -> Self {
        SssError::Bot(value)
    }
}

/// Parsed controller code from the SSS inquiry response.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SssInfo {
    /// Controller code byte (`data[0]`).
    pub code: u8,
    /// Mapped model prefix + code, e.g. `SSS6690-B1`.
    pub controller_part: String,
}

/// Complete result of the SSS probe.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SssProbe {
    /// Controller identity.
    pub info: SssInfo,
    /// 6-byte flash IDs for valid CE records.
    pub flash_ids: Vec<Vec<u8>>,
    /// Count of matching CE slots (max 4).
    pub ce_count: u32,
    /// 2 if the secondary ID matches on the masked byte, else 1.
    pub channel_factor: u32,
}

fn model_prefix(code: u8) -> Option<&'static str> {
    match code {
        0x71 => Some("SSS6673-"),
        0x88 => Some("TC58NC6686/SSS6675-"),
        0x87 => Some("SSS6675-"),
        0x91 => Some("SSS6675/SSS6677A-"),
        0xA1 => Some("TC58NC6687/SSS6677-"),
        0xA3 | 0xA5 | 0xA6 | 0xA7 => Some("SSS6677-"),
        0xB0 => Some("TC58NC6688/SSS6690-"),
        0xB1 => Some("SSS6690-"),
        0xB2 => Some("TC58NC6689/SSS6691-"),
        0xB3 => Some("SSS6691-"),
        0xB4 => Some("TC58NC6690/SSS6692-"),
        0xB5 => Some("TC58NC6621/SSS6692-"),
        0xB6 => Some("TC58NC6611/SSS6696-"),
        0xB7 => Some("SSS6697-"),
        0xB9 => Some("SSS6696-"),
        0xBA => Some("TC58NC6623/SSS6698-"),
        0xBB => Some("SSS6698-"),
        0xBD => Some("SSS6695-"),
        0xC0 => Some("SSS6679-"),
        _ => None,
    }
}

/// Parse the 16-byte inquiry response.
pub fn parse_sss_inquiry_response(resp: &[u8]) -> Result<SssInfo, SssError> {
    if resp.is_empty() {
        return Err(SssError::ShortResponse {
            context: "inquiry",
            expected: 1,
            actual: 0,
        });
    }
    let code = resp[0];
    let controller_part = match model_prefix(code) {
        Some(prefix) => format!("{prefix}{code:02X}"),
        None => format!("Unknown-0x{code:02X}"),
    };
    Ok(SssInfo {
        code,
        controller_part,
    })
}

fn be32(bytes: &[u8]) -> u32 {
    u32::from_be_bytes([bytes[0], bytes[1], bytes[2], bytes[3]])
}

fn be16(bytes: &[u8]) -> u16 {
    u16::from_be_bytes([bytes[0], bytes[1]])
}

/// Parse the 512-byte CID/flash response.
pub fn parse_sss_flash_response(resp: &[u8]) -> Result<(Vec<Vec<u8>>, u32, u32), SssError> {
    if resp.len() < 1 + 8 * 18 {
        return Err(SssError::ShortResponse {
            context: "flash",
            expected: 1 + 8 * 18,
            actual: resp.len(),
        });
    }
    let mut a = [0u32; 8];
    let mut c = [0u32; 8];
    let mut flash_ids = Vec::new();
    for (k, slot) in a.iter_mut().enumerate() {
        let rec = 1 + 18 * k;
        let record = &resp[rec..rec + 18];
        *slot = be32(&record[0..4]);
        let b = be16(&record[4..6]);
        c[k] = be32(&record[9..13]);
        if *slot != 0 && *slot != 0xFFFF_FFFF {
            let mut id = [0u8; 6];
            id[..4].copy_from_slice(&record[0..4]);
            id[4..].copy_from_slice(&b.to_be_bytes());
            flash_ids.push(id.to_vec());
        }
    }
    if a[0] == 0 || a[0] == 0xFFFF_FFFF {
        return Err(SssError::InvalidResponse);
    }
    let first_masked = a[0] & 0x00FF_0000;
    let mut ce_count = 1u32;
    for slot in a.iter().take(4).skip(1) {
        if (*slot & 0x00FF_0000) == first_masked {
            ce_count += 1;
        }
    }
    let channel_factor = if (c[0] & 0x00FF_0000) == first_masked {
        2
    } else {
        1
    };
    Ok((flash_ids, ce_count, channel_factor))
}

/// Execute the SSS probe sequence.
pub async fn probe_sss<T: UsbTransport>(
    bot: &mut Bot,
    transport: &mut T,
    ep_out: u8,
    ep_in: u8,
) -> Result<SssProbe, SssError> {
    let inquiry_resp = bot
        .command(transport, ep_out, ep_in, &SSS_CMD_INQUIRY, None, 16)
        .await?;
    let info = parse_sss_inquiry_response(&inquiry_resp)?;

    let mut retried = false;
    let flash_resp = match bot
        .command(transport, ep_out, ep_in, &SSS_CMD_FLASH_PREFIX, None, 512)
        .await
    {
        Ok(resp) if !resp.is_empty() => resp,
        _ => {
            // ChipGenius retry reset sequence (Windows storage IOCTL 0x90020/0x90018
            // have no WebUSB/BOT equivalent; the SCSI reset commands are sent here).
            let _ = bot
                .command(transport, ep_out, ep_in, &SSS_CMD_RESET_2D, None, 0)
                .await;
            let _ = bot
                .command(transport, ep_out, ep_in, &SSS_CMD_RESET_0801, None, 0)
                .await;
            retried = true;
            let mut cdb = SSS_CMD_FLASH_PREFIX;
            cdb[1] = 0x03;
            bot.command(transport, ep_out, ep_in, &cdb, None, 512)
                .await?
        }
    };
    let (flash_ids, ce_count, channel_factor) = parse_sss_flash_response(&flash_resp)?;

    if retried {
        let _ = bot
            .command(transport, ep_out, ep_in, &SSS_CMD_POST_2B, None, 0)
            .await;
        let _ = bot
            .command(transport, ep_out, ep_in, &SSS_CMD_POST_1D, None, 0)
            .await;
    }

    Ok(SssProbe {
        info,
        flash_ids,
        ce_count,
        channel_factor,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn maps_sss_controller_codes() {
        assert_eq!(
            parse_sss_inquiry_response(&[0xB1]).unwrap().controller_part,
            "SSS6690-B1"
        );
        assert_eq!(
            parse_sss_inquiry_response(&[0x71]).unwrap().controller_part,
            "SSS6673-71"
        );
        assert_eq!(
            parse_sss_inquiry_response(&[0x00]).unwrap().controller_part,
            "Unknown-0x00"
        );
    }

    #[test]
    fn parses_ce_records_and_ce_count() {
        let mut resp = vec![0u8; 512];
        // CE0 record at 1: A=2C6444B3, B=AA55
        resp[1..5].copy_from_slice(&[0x2C, 0x64, 0x44, 0xB3]);
        resp[5..7].copy_from_slice(&[0xAA, 0x55]);
        // CE1 record at 19: same masked second byte 0x64
        resp[19..23].copy_from_slice(&[0x2C, 0x64, 0x44, 0xC3]);
        resp[23..25].copy_from_slice(&[0xBB, 0x66]);
        let (ids, ce, ch) = parse_sss_flash_response(&resp).unwrap();
        assert_eq!(ce, 2);
        assert_eq!(ch, 1);
        assert_eq!(ids[0], vec![0x2C, 0x64, 0x44, 0xB3, 0xAA, 0x55]);
        assert_eq!(ids[1], vec![0x2C, 0x64, 0x44, 0xC3, 0xBB, 0x66]);
    }
}
