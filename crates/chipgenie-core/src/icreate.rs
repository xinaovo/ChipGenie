#![forbid(unsafe_code)]
//! iCreate (i5128/i5188) vendor-specific SCSI probe.
//!
//! Recovered from ChipGenius (`0x4b2ccf`):
//! 1. Extended INQUIRY `12 00 00 00 4F 00` (79 bytes IN) — vendor text at
//!    offset `0x24` starts with `"iCreate Technologies Corporation"`, followed
//!    by a model code at `0x44..0x4D`.
//! 2. `C2 01 90 00 00 00 00 00 80 00 69 BA` (12-byte CDB, 128 bytes IN) —
//!    4-byte flash ID at offset `0..4`.

use std::fmt;

use crate::bot::{extended_inquiry_cdb, Bot, BotError, EXTENDED_INQUIRY_ALLOCATION};
use crate::transport::UsbTransport;

/// Command 2: read iCreate flash ID (12-byte CDB, 128 bytes IN).
pub const ICREATE_CMD_FLASH: [u8; 12] = [
    0xC2, 0x01, 0x90, 0x00, 0x00, 0x00, 0x00, 0x00, 0x80, 0x00, 0x69, 0xBA,
];
/// Flash response length.
pub const ICREATE_FLASH_LEN: usize = 0x80;

/// Error from iCreate parsing or probing.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ICreateError {
    /// Underlying BOT/transport failure.
    Bot(BotError),
    /// Response shorter than required.
    ShortResponse {
        context: &'static str,
        expected: usize,
        actual: usize,
    },
    /// Extended INQUIRY did not contain the iCreate signature.
    InvalidResponse,
}

impl fmt::Display for ICreateError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            ICreateError::Bot(err) => write!(f, "{err}"),
            ICreateError::ShortResponse {
                context,
                expected,
                actual,
            } => write!(
                f,
                "short iCreate {context} response: expected at least {expected} bytes, got {actual}"
            ),
            ICreateError::InvalidResponse => write!(f, "invalid iCreate INQUIRY response"),
        }
    }
}

impl std::error::Error for ICreateError {}

impl From<BotError> for ICreateError {
    fn from(value: BotError) -> Self {
        ICreateError::Bot(value)
    }
}

/// Complete result of the iCreate probe.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ICreateProbe {
    /// Mapped controller model (e.g. `i5128`, `i5188`).
    pub controller_part: String,
    /// Valid 4-byte flash ID, if non-erased.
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

/// Parse iCreate's extended INQUIRY response (offset `0x24..`).
pub fn parse_icreate_inquiry(resp: &[u8]) -> Result<String, ICreateError> {
    const PREFIX: &[u8] = b"iCreate Technologies Corporation";
    if resp.len() < 0x24 + PREFIX.len() {
        return Err(ICreateError::ShortResponse {
            context: "INQUIRY",
            expected: 0x24 + PREFIX.len(),
            actual: resp.len(),
        });
    }
    let slice = &resp[0x24..];
    if !slice.starts_with(PREFIX) {
        return Err(ICreateError::InvalidResponse);
    }
    let tail = &slice[PREFIX.len()..];
    let code = trim_at_nul(&tail[..tail.len().min(12)]);
    let model = if code.starts_with("i80121043") {
        "i5128".to_string()
    } else if code.starts_with("i80122000") {
        "i5188".to_string()
    } else if !code.is_empty() {
        code
    } else {
        "iCreate".to_string()
    };
    Ok(model)
}

/// Parse iCreate's 128-byte flash response (first 4 bytes).
pub fn parse_icreate_flash(resp: &[u8]) -> Result<Vec<Vec<u8>>, ICreateError> {
    if resp.len() < 4 {
        return Err(ICreateError::ShortResponse {
            context: "flash",
            expected: 4,
            actual: resp.len(),
        });
    }
    let id = &resp[..4];
    if id.iter().all(|b| *b == 0x00) || id.iter().all(|b| *b == 0xFF) {
        return Ok(Vec::new());
    }
    Ok(vec![id.to_vec()])
}

/// Execute the iCreate probe sequence.
pub async fn probe_icreate<T: UsbTransport>(
    bot: &mut Bot,
    transport: &mut T,
    ep_out: u8,
    ep_in: u8,
) -> Result<ICreateProbe, ICreateError> {
    let inqu_resp = bot
        .command(
            transport,
            ep_out,
            ep_in,
            &extended_inquiry_cdb(),
            None,
            EXTENDED_INQUIRY_ALLOCATION as usize,
        )
        .await?;
    let controller_part = parse_icreate_inquiry(&inqu_resp)?;

    let flash_resp = bot
        .command(
            transport,
            ep_out,
            ep_in,
            &ICREATE_CMD_FLASH,
            None,
            ICREATE_FLASH_LEN,
        )
        .await?;
    let flash_ids = parse_icreate_flash(&flash_resp)?;
    let ce_count = if flash_ids.is_empty() { 0 } else { 1 };

    Ok(ICreateProbe {
        controller_part,
        flash_ids,
        ce_count,
        channel_factor: 1,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_icreate_models_and_flash() {
        let mut resp = vec![0u8; 0x4F];
        let text = b"iCreate Technologies Corporationi80122000";
        resp[0x24..0x24 + text.len()].copy_from_slice(text);
        assert_eq!(parse_icreate_inquiry(&resp).unwrap(), "i5188");

        let text2 = b"iCreate Technologies Corporationi80121043";
        resp[0x24..0x24 + text2.len()].copy_from_slice(text2);
        assert_eq!(parse_icreate_inquiry(&resp).unwrap(), "i5128");

        assert_eq!(
            parse_icreate_flash(&[0xEC, 0xDE, 0x98, 0xCE]).unwrap(),
            vec![vec![0xEC, 0xDE, 0x98, 0xCE]]
        );
        assert!(parse_icreate_flash(&[0xFF; 4]).unwrap().is_empty());
    }
}
