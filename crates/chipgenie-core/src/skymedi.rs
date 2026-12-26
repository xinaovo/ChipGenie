#![forbid(unsafe_code)]
//! Skymedi (SK621x/622x/623x/6281) vendor-specific probe.
//!
//! Common path recovered from ChipGenius's Skymedi probe:
//! 1. `CA` inquiry (512 bytes) -> model mapping
//! 2. optional `C0 00 00 FC B0 14` for SK6221/SK6222 discrimination
//! 3. `C0 00 00 00 02` register probe (4 bytes)
//! 4. register save / conditional register write / `C8` 512-byte flash read
//! 5. register restore commands
//!
//! The extended 4-iteration register sequence executed when step 3 returns
//! `0x17640000` is documented in RE/VENDOR_PROBES.md but not sent by this
//! implementation yet.

use std::fmt;

use crate::bot::{Bot, BotError};
use crate::transport::UsbTransport;

/// Inquiry command: `CA` (10-byte CDB, 512-byte response).
pub const SKYMEDI_CMD_INQUIRY: [u8; 10] = [0xCA, 0, 0, 0, 0, 0, 0, 0, 0, 0];
/// Optional SK6221/SK6222 discriminator: `C0 00 00 FC B0 14`.
pub const SKYMEDI_CMD_SK6221: [u8; 10] = [0xC0, 0x00, 0x00, 0xFC, 0xB0, 0x14, 0, 0, 0, 0];
/// Register probe command: `C0 00 00 00 02` (4-byte response).
pub const SKYMEDI_CMD_PROBE: [u8; 10] = [0xC0, 0x00, 0x00, 0x00, 0x02, 0, 0, 0, 0, 0];
/// Save byte at register `40 98`.
pub const SKYMEDI_CMD_READ_4098: [u8; 10] = [0xC0, 0x00, 0x00, 0xFC, 0x40, 0x98, 0, 0, 0, 0];
/// Write register `40 98` (length 10; CDB[9] is written byte on restore).
pub const SKYMEDI_CMD_WRITE_4098: [u8; 10] = [0xC1, 0x04, 0x00, 0xFC, 0x40, 0x98, 0, 0, 0, 0];
/// Read register `B0 04` (length 16, 4-byte response).
pub const SKYMEDI_CMD_READ_B004: [u8; 16] = [
    0xC0, 0x00, 0x00, 0xFC, 0xB0, 0x04, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0,
];
/// Write register `B0 04` (length 16, 4-byte payload in CDB[6..10]).
pub const SKYMEDI_CMD_WRITE_B004: [u8; 16] = [
    0xC1, 0x04, 0x00, 0xFC, 0xB0, 0x04, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0,
];
/// Read register `B0 00` (length 16, 4-byte response).
pub const SKYMEDI_CMD_READ_B000: [u8; 16] = [
    0xC0, 0x00, 0x00, 0xFC, 0xB0, 0x00, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0,
];
/// Write register `B0 00` (length 16, 4-byte payload in CDB[6..10]).
pub const SKYMEDI_CMD_WRITE_B000: [u8; 16] = [
    0xC1, 0x04, 0x00, 0xFC, 0xB0, 0x00, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0,
];
/// Read flash info: `C8` (10-byte CDB, 512-byte response).
pub const SKYMEDI_CMD_FLASH: [u8; 10] = [0xC8, 0, 0, 0, 0, 0, 0, 0, 0, 0];

/// Error from Skymedi parsing/probing.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SkymediError {
    /// Underlying BOT/transport failure.
    Bot(BotError),
    /// Response shorter than required.
    ShortResponse {
        context: &'static str,
        expected: usize,
        actual: usize,
    },
    /// Inquiry did not contain a valid signature/model.
    InvalidResponse,
}

impl fmt::Display for SkymediError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            SkymediError::Bot(err) => write!(f, "{err}"),
            SkymediError::ShortResponse {
                context,
                expected,
                actual,
            } => write!(
                f,
                "short Skymedi {context} response: expected at least {expected} bytes, got {actual}"
            ),
            SkymediError::InvalidResponse => write!(f, "invalid Skymedi response"),
        }
    }
}

impl std::error::Error for SkymediError {}

impl From<BotError> for SkymediError {
    fn from(value: BotError) -> Self {
        SkymediError::Bot(value)
    }
}

/// Parsed controller identity.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SkymediInfo {
    /// Big-endian dword from inquiry response bytes 0..4.
    pub code: u32,
    /// Controller model string.
    pub controller_part: String,
    /// True for models using the 12-byte CE record layout.
    pub flag54: bool,
    /// Device has an extended register path (not implemented yet).
    pub extended_registers: bool,
}

/// Complete result of the Skymedi probe.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SkymediProbe {
    /// Controller identity.
    pub info: SkymediInfo,
    /// 6-byte flash IDs.
    pub flash_ids: Vec<Vec<u8>>,
    /// CE count.
    pub ce_count: u32,
    /// Channel factor (1 or 2).
    pub channel_factor: u32,
}

fn be32(bytes: &[u8]) -> u32 {
    u32::from_be_bytes([bytes[0], bytes[1], bytes[2], bytes[3]])
}

fn valid_signature(high16: u16) -> bool {
    matches!(
        high16,
        0x1603 | 0x2806 | 0x2807 | 0x1226 | 0x1221 | 0x1227 | 0x1231 | 0x0010
    )
}

/// Parse the 512-byte inquiry response into model + layout flag.
pub fn parse_skymedi_inquiry_response(resp: &[u8]) -> Result<SkymediInfo, SkymediError> {
    if resp.len() < 9 {
        return Err(SkymediError::ShortResponse {
            context: "inquiry",
            expected: 9,
            actual: resp.len(),
        });
    }
    let code = be32(&resp[0..4]);
    let high16 = (code >> 16) as u16;
    if !valid_signature(high16) {
        return Err(SkymediError::InvalidResponse);
    }
    let (controller_part, flag54) = match code {
        0x1603_0801 => ("SK6281AA".to_string(), false),
        0x1603_1109 => ("SK6281AB".to_string(), false),
        0x2806_0100 => ("SK6211AA".to_string(), false),
        0x2806_0200 => ("SK6211BA".to_string(), false),
        0x2806_0300 => ("SK6211BB".to_string(), true),
        0x2807_0100 => ("SK6213AA/SK6215".to_string(), false),
        0x2807_0200 => ("SK6215AA/SK6213".to_string(), false),
        0x1226_1102 => {
            let suffix = if resp[8] == 0x80 { "AA" } else { "BA" };
            (format!("SK6226{suffix}"), false)
        }
        0x1221_1494 | 0x1221_0782 | 0x1221_0901 | 0x1221_1406 | 0x1221_1764 => {
            ("SK6221".to_string(), true)
        }
        0x0010_1006 => ("SK6216".to_string(), false),
        0x1227_0101 => ("SK6236A".to_string(), true),
        0x1231_0832 | 0x1231_0806 | 0x1231_0874 => ("SK6231".to_string(), true),
        _ => (format!("Unknown - {code:04X}"), true),
    };
    Ok(SkymediInfo {
        code,
        controller_part,
        flag54,
        extended_registers: false,
    })
}

/// Parse the 512-byte `C8` flash response according to the record layout flag.
pub fn parse_skymedi_flash_response(
    resp: &[u8],
    flag54: bool,
) -> Result<(Vec<Vec<u8>>, u32, u32), SkymediError> {
    let record_len = if flag54 { 12 } else { 10 };
    let needed = record_len * 4;
    if resp.len() < needed {
        return Err(SkymediError::ShortResponse {
            context: "flash",
            expected: needed,
            actual: resp.len(),
        });
    }
    let mut a = [0u32; 4];
    let mut c = [0u32; 4];
    let mut flash_ids = Vec::new();
    for (k, slot) in a.iter_mut().enumerate() {
        let rec = record_len * k;
        let record = &resp[rec..rec + record_len];
        *slot = be32(&record[0..4]);
        let (id, cval) = if flag54 {
            let mut id6 = [0u8; 6];
            id6.copy_from_slice(&record[0..6]);
            (id6.to_vec(), be32(&record[6..10]))
        } else {
            // Literal ChipGenius formatting: B is one byte in the low byte of a
            // dword, padded to 4 hex digits -> "00" + hex(byte).
            let id6 = vec![record[0], record[1], record[2], record[3], 0x00, record[4]];
            (id6, be32(&record[5..9]))
        };
        c[k] = cval;
        if *slot != 0 && *slot != 0xFFFF_FFFF {
            flash_ids.push(id);
        }
    }
    if a[0] == 0 || a[0] == 0xFFFF_FFFF {
        return Err(SkymediError::InvalidResponse);
    }
    let first_masked = a[0] & 0x00FF_0000;
    let mut ce_count = 1u32;
    for slot in a.iter().skip(1) {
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

/// Execute the main Skymedi probe path.
pub async fn probe_skymedi<T: UsbTransport>(
    bot: &mut Bot,
    transport: &mut T,
    ep_out: u8,
    ep_in: u8,
) -> Result<SkymediProbe, SkymediError> {
    let inqu = bot
        .command(transport, ep_out, ep_in, &SKYMEDI_CMD_INQUIRY, None, 512)
        .await?;
    let mut info = parse_skymedi_inquiry_response(&inqu)?;

    if info.controller_part == "SK6221" {
        let resp = bot
            .command(transport, ep_out, ep_in, &SKYMEDI_CMD_SK6221, None, 4)
            .await?;
        if resp.len() >= 2 && resp[1] == 0 {
            info.controller_part = "SK6222".to_string();
            info.flag54 = true;
        }
    }

    let probe = bot
        .command(transport, ep_out, ep_in, &SKYMEDI_CMD_PROBE, None, 4)
        .await?;
    if probe.len() >= 4 && be32(&probe[0..4]) == 0x1764_0000 {
        // Extended 4-iteration register sequence not yet implemented; continue
        // directly with the common C8 path.
        info.extended_registers = true;
    }

    // Common path: save byte at 40 98, read B0 04, conditionally update B0 04,
    // then read the 512-byte C8 flash response.
    let saved_resp = bot
        .command(transport, ep_out, ep_in, &SKYMEDI_CMD_READ_4098, None, 4)
        .await?;
    let saved_byte = saved_resp.first().copied().unwrap_or(0);
    let b004_resp = bot
        .command(transport, ep_out, ep_in, &SKYMEDI_CMD_READ_B004, None, 4)
        .await?;
    let b004 = if b004_resp.len() >= 4 {
        be32(&b004_resp[0..4])
    } else {
        0
    };
    if saved_byte != 0x4A && (saved_byte == 0x4D || saved_byte == 0x55) {
        let mut cdb = SKYMEDI_CMD_WRITE_B004;
        cdb[6..10].copy_from_slice(&(b004 | 0x1000_1000).to_le_bytes());
        let _ = bot.command(transport, ep_out, ep_in, &cdb, None, 0).await;
    }

    let flash_resp = bot
        .command(transport, ep_out, ep_in, &SKYMEDI_CMD_FLASH, None, 512)
        .await?;
    let (flash_ids, ce_count, channel_factor) =
        parse_skymedi_flash_response(&flash_resp, info.flag54)?;

    // Restore modified registers (best effort, mirroring ChipGenius cleanup).
    let mut cdb_4098 = SKYMEDI_CMD_WRITE_4098;
    cdb_4098[9] = saved_byte;
    let _ = bot
        .command(transport, ep_out, ep_in, &cdb_4098, None, 0)
        .await;
    let mut cdb_b004 = SKYMEDI_CMD_WRITE_B004;
    cdb_b004[6..10].copy_from_slice(&b004.to_le_bytes());
    let _ = bot
        .command(transport, ep_out, ep_in, &cdb_b004, None, 0)
        .await;

    Ok(SkymediProbe {
        info,
        flash_ids,
        ce_count,
        channel_factor,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn inqu(code: u32) -> Vec<u8> {
        let mut resp = vec![0u8; 512];
        resp[..4].copy_from_slice(&code.to_be_bytes());
        resp
    }

    #[test]
    fn maps_skymedi_models_and_flags() {
        let a = parse_skymedi_inquiry_response(&inqu(0x2806_0300)).unwrap();
        assert_eq!(a.controller_part, "SK6211BB");
        assert!(a.flag54);

        let mut b = inqu(0x1226_1102);
        b[8] = 0x80;
        assert_eq!(
            parse_skymedi_inquiry_response(&b).unwrap().controller_part,
            "SK6226AA"
        );
        assert_eq!(
            parse_skymedi_inquiry_response(&inqu(0x1221_1494))
                .unwrap()
                .controller_part,
            "SK6221"
        );
        assert!(parse_skymedi_inquiry_response(&inqu(0xDEAD_0000)).is_err());
    }

    #[test]
    fn parses_flash_layouts() {
        // flag54=true (12-byte records): contiguous 6-byte ID.
        let mut resp = vec![0u8; 512];
        resp[..6].copy_from_slice(&[0x2C, 0x64, 0x44, 0xB3, 0xAA, 0x55]);
        let (ids, ce, ch) = parse_skymedi_flash_response(&resp, true).unwrap();
        assert_eq!(ce, 1);
        assert_eq!(ch, 1);
        assert_eq!(ids[0], vec![0x2C, 0x64, 0x44, 0xB3, 0xAA, 0x55]);

        // flag54=false (10-byte records): 4-byte A + "00" + byte.
        let mut resp2 = vec![0u8; 512];
        resp2[..5].copy_from_slice(&[0x2C, 0x64, 0x44, 0xB3, 0xAA]);
        let (ids2, _, _) = parse_skymedi_flash_response(&resp2, false).unwrap();
        assert_eq!(ids2[0], vec![0x2C, 0x64, 0x44, 0xB3, 0x00, 0xAA]);
    }
}
