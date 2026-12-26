#![forbid(unsafe_code)]
//! Phison vendor-specific SCSI probe (PS2251 family).
//!
//! Recovered from ChipGenius's Phison probe routine:
//!   1. `06 1D 00 00 41 57 ...` (12-byte CDB, no data) — prepare/handshake.
//!   2. `06 05 ...` (12-byte CDB, 528 bytes IN) — controller/firmware info.
//!   3. `06 56 ...` (12-byte CDB, 512 bytes IN) — flash information; the first
//!      6 response bytes are the flash ID (displayed in order).

use std::fmt;

use crate::bot::{Bot, BotError};
use crate::transport::UsbTransport;

/// Command 1: Phison prepare/handshake command.
pub const PHISON_CMD_INIT: [u8; 12] = [0x06, 0x1D, 0, 0, 0x41, 0x57, 0, 0, 0, 0, 0, 0];
/// Command 2: read controller/firmware info (528-byte response).
pub const PHISON_CMD_INFO: [u8; 12] = [0x06, 0x05, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0];
/// Command 3: read flash info (512-byte response).
pub const PHISON_CMD_FLASH: [u8; 12] = [0x06, 0x56, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0];
/// Length of the controller/firmware response (`0x210` = 528 bytes).
pub const PHISON_INFO_LEN: usize = 0x210;
/// Length of the flash response (512 bytes).
pub const PHISON_FLASH_LEN: usize = 512;

/// Error from Phison response parsing or probing.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PhisonError {
    /// Underlying BOT/transport failure.
    Bot(BotError),
    /// Response shorter than required.
    ShortResponse {
        context: &'static str,
        expected: usize,
        actual: usize,
    },
    /// Info response did not contain a plausible variant code.
    InvalidInfo,
}

impl fmt::Display for PhisonError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            PhisonError::Bot(err) => write!(f, "{err}"),
            PhisonError::ShortResponse {
                context,
                expected,
                actual,
            } => write!(
                f,
                "short Phison {context} response: expected at least {expected} bytes, got {actual}"
            ),
            PhisonError::InvalidInfo => write!(f, "invalid Phison controller info response"),
        }
    }
}

impl std::error::Error for PhisonError {}

impl From<BotError> for PhisonError {
    fn from(value: BotError) -> Self {
        PhisonError::Bot(value)
    }
}

/// Parsed controller info from the 528-byte command-2 response.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PhisonInfo {
    /// Suffix byte (response offset `0x17f`).
    pub suffix: u8,
    /// Model high byte (response offset `0x17e`).
    pub model_high: u8,
    /// Formatted controller name, e.g. `PS2251-03(PS2303)`.
    pub controller_part: String,
}

/// Complete result of the Phison probe sequence.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PhisonProbe {
    /// Parsed controller info.
    pub info: PhisonInfo,
    /// Valid flash IDs from command 3.
    pub flash_ids: Vec<[u8; 6]>,
}

/// Parse the controller/firmware info response.
///
/// ChipGenius formats the model as
/// `"PS2251-" + hex2(resp[0x17f]) + "(PS" + hex2(resp[0x17e]) + hex2(resp[0x17f]) + ")"`.
pub fn parse_phison_info_response(resp: &[u8]) -> Result<PhisonInfo, PhisonError> {
    if resp.len() <= 0x17F {
        return Err(PhisonError::ShortResponse {
            context: "info",
            expected: 0x180,
            actual: resp.len(),
        });
    }
    let suffix = resp[0x17F];
    let model_high = resp[0x17E];
    if suffix == 0xFF && model_high == 0xFF {
        return Err(PhisonError::InvalidInfo);
    }
    let controller_part = format!("PS2251-{suffix:02X}(PS{model_high:02X}{suffix:02X})");
    Ok(PhisonInfo {
        suffix,
        model_high,
        controller_part,
    })
}

/// Parse command 3's 512-byte flash response.
///
/// ChipGenius copies the first six response bytes into the displayed flash ID;
/// bytes `0..4` are treated as a big-endian 32-bit value and bytes `4..6` as a
/// two-byte value, which together yield the six bytes in order.
pub fn parse_phison_flash_response(resp: &[u8]) -> Result<Vec<[u8; 6]>, PhisonError> {
    if resp.len() < 6 {
        return Err(PhisonError::ShortResponse {
            context: "flash",
            expected: 6,
            actual: resp.len(),
        });
    }
    let mut id = [0u8; 6];
    id.copy_from_slice(&resp[..6]);
    if id.iter().all(|b| *b == 0x00) || id.iter().all(|b| *b == 0xFF) {
        return Ok(Vec::new());
    }
    Ok(vec![id])
}

/// Execute the Phison probe sequence and return controller + flash information.
pub async fn probe_phison<T: UsbTransport>(
    bot: &mut Bot,
    transport: &mut T,
    ep_out: u8,
    ep_in: u8,
) -> Result<PhisonProbe, PhisonError> {
    // 1. Prepare/handshake (no data phase).
    let _ = bot
        .command(transport, ep_out, ep_in, &PHISON_CMD_INIT, None, 0)
        .await?;

    // 2. Controller/firmware info (528 bytes IN).
    let info_resp = bot
        .command(
            transport,
            ep_out,
            ep_in,
            &PHISON_CMD_INFO,
            None,
            PHISON_INFO_LEN,
        )
        .await?;
    let info = parse_phison_info_response(&info_resp)?;

    // 3. Flash info (512 bytes IN).
    let flash_resp = bot
        .command(
            transport,
            ep_out,
            ep_in,
            &PHISON_CMD_FLASH,
            None,
            PHISON_FLASH_LEN,
        )
        .await?;
    let flash_ids = parse_phison_flash_response(&flash_resp)?;

    Ok(PhisonProbe { info, flash_ids })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn info_response(high: u8, low: u8) -> Vec<u8> {
        let mut data = vec![0u8; PHISON_INFO_LEN];
        data[0x17E] = high;
        data[0x17F] = low;
        data
    }

    fn flash_response() -> Vec<u8> {
        let mut data = vec![0u8; PHISON_FLASH_LEN];
        data[..6].copy_from_slice(&[0x2C, 0x64, 0x44, 0xB3, 0xAA, 0x55]);
        data
    }

    #[test]
    fn parses_ps2251_model_name() {
        let info = parse_phison_info_response(&info_response(0x23, 0x03)).unwrap();
        assert_eq!(info.suffix, 0x03);
        assert_eq!(info.model_high, 0x23);
        assert_eq!(info.controller_part, "PS2251-03(PS2303)");
    }

    #[test]
    fn parses_flash_id_and_skips_erased() {
        assert_eq!(
            parse_phison_flash_response(&flash_response()).unwrap(),
            vec![[0x2C, 0x64, 0x44, 0xB3, 0xAA, 0x55]]
        );
        let mut erased = vec![0u8; PHISON_FLASH_LEN];
        erased[..6].fill(0xFF);
        assert!(parse_phison_flash_response(&erased).unwrap().is_empty());
    }

    #[test]
    fn rejects_short_or_erased_info() {
        assert!(matches!(
            parse_phison_info_response(&[0u8; 10]),
            Err(PhisonError::ShortResponse { .. })
        ));
        assert_eq!(
            parse_phison_info_response(&info_response(0xFF, 0xFF)),
            Err(PhisonError::InvalidInfo)
        );
    }
}
