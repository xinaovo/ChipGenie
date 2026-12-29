#![forbid(unsafe_code)]
//! Netac (`F5`) vendor-specific SCSI probe.
//!
//! Recovered from ChipGenius (`0x4b5fcd`):
//! 1. `F5 01 00 ...` (12-byte CDB, `0x18` bytes IN) — controller info (`NT...`).
//! 2. `F5 09 00 ...` (12-byte CDB, `0x18` bytes IN) — firmware/hardware version.
//! 3. `F5 00 00 00 00 00 00 00 08 00 00 00` (12-byte CDB, `0x100` bytes IN) —
//!    6-byte flash ID at offset `0..6`.

use std::fmt;

use crate::bot::{Bot, BotError};
use crate::transport::UsbTransport;

/// Command 1: Netac info (`F5 01`, 24 bytes IN).
pub const NETAC_CMD_INFO: [u8; 12] = [0xF5, 0x01, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0];
/// Command 2: Netac version (`F5 09`, 24 bytes IN).
pub const NETAC_CMD_VERSION: [u8; 12] = [0xF5, 0x09, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0];
/// Command 3: Netac flash ID (`F5 00 ... 08`, 256 bytes IN).
pub const NETAC_CMD_FLASH: [u8; 12] = [0xF5, 0x00, 0, 0, 0, 0, 0, 0, 0x08, 0, 0, 0];

/// Error from Netac parsing or probing.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum NetacError {
    /// Underlying BOT/transport failure.
    Bot(BotError),
    /// Response shorter than required.
    ShortResponse {
        context: &'static str,
        expected: usize,
        actual: usize,
    },
    /// Info response did not start with `NT`.
    InvalidResponse,
}

impl fmt::Display for NetacError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            NetacError::Bot(err) => write!(f, "{err}"),
            NetacError::ShortResponse {
                context,
                expected,
                actual,
            } => write!(
                f,
                "short Netac {context} response: expected at least {expected} bytes, got {actual}"
            ),
            NetacError::InvalidResponse => write!(f, "invalid Netac controller response"),
        }
    }
}

impl std::error::Error for NetacError {}

impl From<BotError> for NetacError {
    fn from(value: BotError) -> Self {
        NetacError::Bot(value)
    }
}

/// Complete result of the Netac probe.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NetacProbe {
    /// Controller model string (e.g. `NT2039`).
    pub controller_part: String,
    /// Optional version string from command 2.
    pub version: Option<String>,
    /// Valid 6-byte flash ID, if non-erased.
    pub flash_ids: Vec<Vec<u8>>,
    /// CE count (0 or 1).
    pub ce_count: u32,
    /// Channel factor.
    pub channel_factor: u32,
}

fn trim_at_nul(bytes: &[u8]) -> String {
    let end = bytes.iter().position(|b| *b == 0).unwrap_or(bytes.len());
    String::from_utf8_lossy(&bytes[..end]).trim().to_string()
}

/// Parse Netac command 1's 24-byte info response.
pub fn parse_netac_info_response(resp: &[u8]) -> Result<String, NetacError> {
    if resp.len() < 4 {
        return Err(NetacError::ShortResponse {
            context: "info",
            expected: 4,
            actual: resp.len(),
        });
    }
    let text = trim_at_nul(&resp[..resp.len().min(0x18)]);
    if !text.starts_with("NT") {
        return Err(NetacError::InvalidResponse);
    }
    Ok(text)
}

/// Parse Netac command 2's 24-byte version response.
pub fn parse_netac_version_response(resp: &[u8]) -> Option<String> {
    let text = trim_at_nul(&resp[..resp.len().min(0x18)]);
    if text.is_empty() {
        None
    } else {
        Some(text)
    }
}

/// Parse Netac command 3's flash response (first 6 bytes).
pub fn parse_netac_flash_response(resp: &[u8]) -> Result<Vec<Vec<u8>>, NetacError> {
    if resp.len() < 6 {
        return Err(NetacError::ShortResponse {
            context: "flash",
            expected: 6,
            actual: resp.len(),
        });
    }
    let id = &resp[..6];
    if id.iter().all(|b| *b == 0x00) || id.iter().all(|b| *b == 0xFF) {
        return Ok(Vec::new());
    }
    Ok(vec![id.to_vec()])
}

/// Execute the Netac probe sequence.
pub async fn probe_netac<T: UsbTransport>(
    bot: &mut Bot,
    transport: &mut T,
    ep_out: u8,
    ep_in: u8,
) -> Result<NetacProbe, NetacError> {
    let info_resp = bot
        .command(transport, ep_out, ep_in, &NETAC_CMD_INFO, None, 0x18)
        .await?;
    let controller_part = parse_netac_info_response(&info_resp)?;

    let version = bot
        .command(transport, ep_out, ep_in, &NETAC_CMD_VERSION, None, 0x18)
        .await
        .ok()
        .and_then(|resp| parse_netac_version_response(&resp));

    let flash_resp = bot
        .command(transport, ep_out, ep_in, &NETAC_CMD_FLASH, None, 0x100)
        .await?;
    let flash_ids = parse_netac_flash_response(&flash_resp)?;
    let ce_count = if flash_ids.is_empty() { 0 } else { 1 };

    Ok(NetacProbe {
        controller_part,
        version,
        flash_ids,
        ce_count,
        channel_factor: 1,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_netac_responses() {
        assert_eq!(parse_netac_info_response(b"NT2039\0\0").unwrap(), "NT2039");
        assert_eq!(
            parse_netac_info_response(b"INVALID"),
            Err(NetacError::InvalidResponse)
        );
        assert_eq!(
            parse_netac_version_response(b"Ver 1.0\0"),
            Some("Ver 1.0".to_string())
        );
        assert_eq!(
            parse_netac_flash_response(&[0xAD, 0xDE, 0x94, 0xEB, 0x74, 0x44]).unwrap(),
            vec![vec![0xAD, 0xDE, 0x94, 0xEB, 0x74, 0x44]]
        );
    }
}
