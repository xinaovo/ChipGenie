#![forbid(unsafe_code)]
//! ITE / IT vendor-specific probe (UT167/IT1167, UT311/CR311, UT336/CR336).

use std::fmt;

use crate::bot::{Bot, BotError};
use crate::transport::UsbTransport;

/// INQUIRY command used by the ITE probe (allocation length 0xB4 = 180).
pub const ITE_CMD_INQUIRY: [u8; 6] = [0x12, 0x00, 0x00, 0x00, 0xB4, 0x00];
/// INQUIRY response length.
pub const ITE_INQUIRY_LEN: usize = 0xB4;
/// UT path command 2 (`F2`, 34-byte response).
pub const ITE_CMD_F2: [u8; 10] = [0xF2, 0, 0, 0, 0, 0, 0, 0, 0, 0];
/// UT path command 3 (`FD 10`, flash ID).
pub const ITE_CMD_FD10: [u8; 10] = [0xFD, 0x10, 0, 0, 0, 0, 0, 0, 0, 0];
/// IT path command 4 template (`FD 80 ... <index>`); CDB[6] = loop index.
pub const ITE_CMD_FD80_PREFIX: [u8; 16] = [
    0xFD, 0x80, 0x00, 0x00, 0x00, 0x00, 0x01, 0x00, 0x06, 0x00, 0x00, 0x00, 0x00, 0x01, 0x00, 0x00,
];

/// Error from ITE parsing/probing.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum IteError {
    /// Underlying BOT/transport failure.
    Bot(BotError),
    /// Response shorter than required.
    ShortResponse {
        context: &'static str,
        expected: usize,
        actual: usize,
    },
    /// Unrecognized INQUIRY vendor signature.
    InvalidResponse,
}

impl fmt::Display for IteError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            IteError::Bot(err) => write!(f, "{err}"),
            IteError::ShortResponse {
                context,
                expected,
                actual,
            } => write!(
                f,
                "short ITE {context} response: expected at least {expected} bytes, got {actual}"
            ),
            IteError::InvalidResponse => write!(f, "invalid ITE INQUIRY signature"),
        }
    }
}

impl std::error::Error for IteError {}

impl From<BotError> for IteError {
    fn from(value: BotError) -> Self {
        IteError::Bot(value)
    }
}

/// Parsed INQUIRY signature/model classification.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct IteInfo {
    /// Signature string (`Utff`, `UTFF`, or `ITEu`).
    pub signature: String,
    /// Controller display name (may include ` - F/W ...` for Utff).
    pub controller_part: String,
    /// Vendor-specific area bytes (payload 0x24..0x34).
    pub vendor_area: [u8; 16],
}

/// Complete result of the ITE probe.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct IteProbe {
    /// Controller identity.
    pub info: IteInfo,
    /// Flash IDs (4/6 bytes each).
    pub flash_ids: Vec<Vec<u8>>,
    /// CE count/multiplier (from F2 response byte 6, or valid slots).
    pub ce_count: u32,
    /// Channel factor.
    pub channel_factor: u32,
}

fn ascii_slice(bytes: &[u8]) -> String {
    let mut end = bytes.len();
    if let Some(pos) = bytes.iter().position(|b| *b == 0) {
        end = pos;
    }
    while end > 0 && bytes[end - 1].is_ascii_whitespace() {
        end -= 1;
    }
    let start = bytes[..end]
        .iter()
        .position(|b| !b.is_ascii_whitespace())
        .unwrap_or(end);
    String::from_utf8_lossy(&bytes[start..end]).to_string()
}

/// Parse the 180-byte INQUIRY response.
pub fn parse_ite_inquiry_response(resp: &[u8]) -> Result<IteInfo, IteError> {
    if resp.len() < 0x34 {
        return Err(IteError::ShortResponse {
            context: "INQUIRY",
            expected: 0x34,
            actual: resp.len(),
        });
    }
    let area = &resp[0x24..0x34];
    let mut vendor_area = [0u8; 16];
    vendor_area.copy_from_slice(area);
    let text = ascii_slice(area);
    let bytes = text.as_bytes();
    if bytes.len() < 4 {
        return Err(IteError::InvalidResponse);
    }
    let signature = &text[..4];
    let s = |start_1based: usize, len: usize| -> String {
        let start = start_1based.saturating_sub(1);
        if start >= bytes.len() {
            return String::new();
        }
        let end = (start + len).min(bytes.len());
        String::from_utf8_lossy(&bytes[start..end]).to_string()
    };
    let controller_part = match signature {
        "UTFF" => {
            let mut model = format!("UT{}", s(6, 3));
            model = model.replace("UT311", "CR311").replace("UT336", "CR336");
            model
        }
        "Utff" => {
            let mut model = format!("UT{} {} - F/W {}", s(6, 3), s(9, 3), s(11, 6));
            model = model.replace("UT167", "UT167(IT1167)");
            model
        }
        "ITEu" => format!("IT{} {}", s(9, 4), s(13, 4)),
        _ => return Err(IteError::InvalidResponse),
    };
    Ok(IteInfo {
        signature: signature.to_string(),
        controller_part,
        vendor_area,
    })
}

/// Parse the UT-path flash response (first 6 bytes) and F2 multiplier.
pub fn parse_ite_ut_flash_response(resp: &[u8]) -> Result<(Vec<Vec<u8>>, u32), IteError> {
    if resp.len() < 4 {
        return Err(IteError::ShortResponse {
            context: "UT flash",
            expected: 4,
            actual: resp.len(),
        });
    }
    let mut id = [0u8; 6];
    id[..4].copy_from_slice(&resp[..4]);
    if resp.len() >= 6 {
        id[4..].copy_from_slice(&resp[4..6]);
    } else if resp.len() == 5 {
        id[4] = resp[4];
        id[5] = 0;
    }
    let all_zero = id.iter().all(|b| *b == 0);
    let all_ff = id.iter().all(|b| *b == 0xFF);
    if all_zero || all_ff {
        return Ok((Vec::new(), 0));
    }
    Ok((vec![id.to_vec()], 1))
}

/// Parse one ITE IT-path `FD 80` response (64+ bytes).
pub fn parse_ite_it_flash_response(resp: &[u8]) -> Result<Vec<Vec<u8>>, IteError> {
    if resp.len() < 13 {
        return Err(IteError::ShortResponse {
            context: "IT flash",
            expected: 13,
            actual: resp.len(),
        });
    }
    let mut ids = Vec::new();
    let a1 = u32::from_be_bytes([resp[0], resp[1], resp[2], resp[3]]);
    let a2 = u32::from_be_bytes([resp[8], resp[9], resp[10], resp[11]]);
    if a1 != 0 && a1 != 0xFFFF_FFFF {
        ids.push(vec![resp[0], resp[1], resp[2], resp[3], resp[4], 0]);
    }
    if a2 != 0 && a2 != 0xFFFF_FFFF {
        ids.push(vec![resp[8], resp[9], resp[10], resp[11], resp[12], 0]);
    }
    Ok(ids)
}

/// Execute the ITE probe sequence.
pub async fn probe_ite<T: UsbTransport>(
    bot: &mut Bot,
    transport: &mut T,
    ep_out: u8,
    ep_in: u8,
) -> Result<IteProbe, IteError> {
    let inqu = bot
        .command(
            transport,
            ep_out,
            ep_in,
            &ITE_CMD_INQUIRY,
            None,
            ITE_INQUIRY_LEN,
        )
        .await?;
    let info = parse_ite_inquiry_response(&inqu)?;

    let mut flash_ids = Vec::new();
    let mut ce_count = 0u32;
    let channel_factor = 1u32;

    match info.signature.as_str() {
        "Utff" => {
            let f2 = bot
                .command(transport, ep_out, ep_in, &ITE_CMD_F2, None, 34)
                .await?;
            if f2.len() >= 7 && f2[6] != 0 {
                ce_count = f2[6] as u32;
            }
            let flash = bot
                .command(transport, ep_out, ep_in, &ITE_CMD_FD10, None, 6)
                .await?;
            let (ids, _) = parse_ite_ut_flash_response(&flash)?;
            flash_ids = ids;
            if ce_count == 0 && !flash_ids.is_empty() {
                ce_count = 1;
            }
        }
        "ITEu" => {
            let mut slots = 0u32;
            for idx in 1..=4u8 {
                let mut cdb = ITE_CMD_FD80_PREFIX;
                cdb[6] = idx;
                let resp = bot
                    .command(transport, ep_out, ep_in, &cdb, None, 64)
                    .await?;
                let ids = parse_ite_it_flash_response(&resp)?;
                if !ids.is_empty() {
                    slots += 1;
                    flash_ids.extend(ids);
                }
            }
            ce_count = slots.max(if flash_ids.is_empty() { 0 } else { 1 });
        }
        _ => {}
    }

    Ok(IteProbe {
        info,
        flash_ids,
        ce_count,
        channel_factor,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn area16(text: &[u8]) -> [u8; 16] {
        let mut area = [b' '; 16];
        let n = text.len().min(16);
        area[..n].copy_from_slice(&text[..n]);
        area
    }

    #[test]
    fn parses_ite_inquiry_signatures() {
        // Utff: chars positions 6..8, 9..11, 11..16.
        let mut resp = vec![0u8; ITE_INQUIRY_LEN];
        resp[0x24..0x34].copy_from_slice(&area16(b"Utff 167 311 1.00"));
        let info = parse_ite_inquiry_response(&resp).unwrap();
        assert_eq!(info.signature, "Utff");
        assert!(info.controller_part.starts_with("UT167"));

        let mut resp = vec![0u8; ITE_INQUIRY_LEN];
        resp[0x24..0x34].copy_from_slice(&area16(b"UTFF 311"));
        let info = parse_ite_inquiry_response(&resp).unwrap();
        assert_eq!(info.controller_part, "CR311");

        let mut resp = vec![0u8; ITE_INQUIRY_LEN];
        resp[0x24..0x34].copy_from_slice(&area16(b"ITEu    1326 310"));
        let info = parse_ite_inquiry_response(&resp).unwrap();
        assert_eq!(info.controller_part, "IT1326  310");
    }

    #[test]
    fn parses_ut_and_it_flash_responses() {
        let (ids, _) = parse_ite_ut_flash_response(&[0x2C, 0x64, 0x44, 0xB3, 0xAA, 0x55]).unwrap();
        assert_eq!(ids[0], vec![0x2C, 0x64, 0x44, 0xB3, 0xAA, 0x55]);
        let mut resp = vec![0u8; 64];
        resp[..5].copy_from_slice(&[0x2C, 0x64, 0x44, 0xB3, 0xAA]);
        let ids = parse_ite_it_flash_response(&resp).unwrap();
        assert_eq!(ids[0], vec![0x2C, 0x64, 0x44, 0xB3, 0xAA, 0x00]);
    }
}
