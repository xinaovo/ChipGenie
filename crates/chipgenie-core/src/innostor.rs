#![forbid(unsafe_code)]
//! Innostor (IS902/IS903/IS916/IS917) vendor-specific probe.

use std::fmt;

use crate::bot::{Bot, BotError};
use crate::transport::UsbTransport;

/// Command 1: INQU vendor command.
pub const INNOSTOR_CMD_INQU: [u8; 16] = [
    0xFC, 0, 0, 0, 0, 0, 0, 0, 0, 0x80, 0, 0, b'I', b'N', b'Q', b'U',
];
/// Transfer length of the INQU response.
pub const INNOSTOR_INQU_LEN: usize = 0x80;
/// Command 2 transfer length (firmware).
pub const INNOSTOR_FIRMWARE_LEN: usize = 0x10;
/// Command 3 transfer length (NAND info).
pub const INNOSTOR_NAND_LEN: usize = 0x200;

/// Innostor controller model class used to choose CDB flags.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum InnostorModel {
    /// IS902
    Is902,
    /// IS902E
    Is902e,
    /// IS916
    Is916,
    /// IS903
    Is903,
    /// IS916EN
    Is916en,
    /// IS917
    Is917,
    /// Unknown controller code.
    Unknown,
}

impl InnostorModel {
    /// Model type index from ChipGenius (`0..5`, `5` unknown not mapped).
    pub fn type_index(self) -> i32 {
        match self {
            InnostorModel::Is902 => 0,
            InnostorModel::Is902e => 1,
            InnostorModel::Is916 => 2,
            InnostorModel::Is903 => 3,
            InnostorModel::Is916en => 4,
            InnostorModel::Is917 => 5,
            InnostorModel::Unknown => -1,
        }
    }

    /// Whether the model has a controller-code string.
    pub fn code(self) -> Option<&'static str> {
        match self {
            InnostorModel::Is902 => Some("IS902"),
            InnostorModel::Is902e => Some("IS902E"),
            InnostorModel::Is916 => Some("IS916"),
            InnostorModel::Is903 => Some("IS903"),
            InnostorModel::Is916en => Some("IS916EN"),
            InnostorModel::Is917 => Some("IS917"),
            InnostorModel::Unknown => None,
        }
    }
}

/// Error from Innostor parsing/probing.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum InnostorError {
    /// Underlying BOT/transport failure.
    Bot(BotError),
    /// Response shorter than required.
    ShortResponse {
        context: &'static str,
        expected: usize,
        actual: usize,
    },
    /// INQU signature/record did not match.
    InvalidResponse,
    /// NAND header was not understood.
    InvalidNandResponse,
}

impl fmt::Display for InnostorError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            InnostorError::Bot(err) => write!(f, "{err}"),
            InnostorError::ShortResponse {
                context,
                expected,
                actual,
            } => write!(
                f,
                "short Innostor {context} response: expected at least {expected} bytes, got {actual}"
            ),
            InnostorError::InvalidResponse => write!(f, "invalid Innostor INQU response"),
            InnostorError::InvalidNandResponse => write!(f, "invalid Innostor NAND response"),
        }
    }
}

impl std::error::Error for InnostorError {}

impl From<BotError> for InnostorError {
    fn from(value: BotError) -> Self {
        InnostorError::Bot(value)
    }
}

/// Parsed controller identity from the INQU response.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct InnostorInfo {
    /// First response byte (`data[0]`), used as a version/mode nibble.
    pub first_byte: u8,
    /// Controller code text (e.g. `IS902E`).
    pub controller_code: String,
    /// Display part string (`CODE-XX`).
    pub controller_part: String,
    /// Model classification.
    pub model: InnostorModel,
    /// True if response `data[0]` is even (ROM-mode behavior).
    pub even_first_byte: bool,
    /// True if a `"TEPF"` record tag was seen.
    pub has_tepf: bool,
    /// True if a `"NAND"` record tag was seen.
    pub has_nand: bool,
    /// Model has `flag38` (IS903).
    pub flag_is903: bool,
    /// Model has `flag78` (IS916EN / IS917).
    pub flag_916en_917: bool,
}

/// Complete result of the Innostor probe.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct InnostorProbe {
    /// Controller info.
    pub info: InnostorInfo,
    /// Firmware display string (`F/W x.xx.xx.xx`), if read.
    pub firmware: Option<String>,
    /// Flash IDs parsed from the NAND response.
    pub flash_ids: Vec<Vec<u8>>,
    /// CE count.
    pub ce_count: u32,
    /// Channel factor: 2 if secondary/primary ID masked byte matches, else 1.
    pub channel_factor: u32,
}

fn trim_ascii(bytes: &[u8]) -> &[u8] {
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
    slice
}

/// Parse the 128-byte INQU response.
pub fn parse_innostor_inqu_response(resp: &[u8]) -> Result<InnostorInfo, InnostorError> {
    if resp.len() < 10 {
        return Err(InnostorError::ShortResponse {
            context: "INQU",
            expected: 10,
            actual: resp.len(),
        });
    }
    if &resp[6..10] != b"INQU" {
        return Err(InnostorError::InvalidResponse);
    }
    let first_byte = resp[0];
    let record_index = resp[5] as usize;
    let record_offset = 6 + 4 * record_index;
    if resp.len() < record_offset + 16 {
        return Err(InnostorError::ShortResponse {
            context: "INQU record",
            expected: record_offset + 16,
            actual: resp.len(),
        });
    }
    let record = trim_ascii(&resp[record_offset..record_offset + 16]);
    if record.len() < 9 || &record[..8] != b"Innostor" {
        return Err(InnostorError::InvalidResponse);
    }
    let code_len = record[8] as usize;
    if code_len == 0 || record.len() < 9 + code_len {
        return Err(InnostorError::InvalidResponse);
    }
    let controller_code = String::from_utf8_lossy(&record[9..9 + code_len]).to_string();

    let mut has_tepf = false;
    let mut has_nand = false;
    for k in 0..=record_index {
        let off = 6 + 4 * k;
        if off + 4 > resp.len() {
            break;
        }
        let tag = &resp[off..off + 4];
        if tag == b"TEPF" {
            has_tepf = true;
        } else if tag == b"NAND" {
            has_nand = true;
        }
    }

    let mut model = match controller_code.as_str() {
        "IS902" => InnostorModel::Is902,
        "IS902E" => InnostorModel::Is902e,
        "IS916" => InnostorModel::Is916,
        "IS903" => InnostorModel::Is903,
        "IS916EN" => InnostorModel::Is916en,
        "IS917" => InnostorModel::Is917,
        _ => InnostorModel::Unknown,
    };
    let mut flag_is903 = model == InnostorModel::Is903;
    let mut flag_916en_917 = matches!(model, InnostorModel::Is916en | InnostorModel::Is917);
    if model == InnostorModel::Is917 && (first_byte & 0xE0) == 0xE0 {
        // ChipGenius special case: treat this IS917 as IS902 and clear flag78.
        model = InnostorModel::Is902;
        flag_916en_917 = false;
    }
    if model == InnostorModel::Is903 {
        flag_is903 = true;
    }

    let controller_part = format!("{controller_code}-{first_byte:02X}");
    Ok(InnostorInfo {
        first_byte,
        controller_code,
        controller_part,
        model,
        even_first_byte: first_byte % 2 == 0,
        has_tepf,
        has_nand,
        flag_is903,
        flag_916en_917,
    })
}

/// Build the command-2 (firmware) CDB for the controller flags.
pub fn innostor_cmd_firmware(info: &InnostorInfo) -> [u8; 16] {
    let cdb1 = if info.flag_is903 || info.flag_916en_917 {
        5
    } else {
        4
    };
    [
        0xFC, cdb1, 0xFE, 0, 0, 0, 0, 0, 0, 0x06, 0, 0, b'N', b'F', b'T', b'L',
    ]
}

/// Build the command-3 (NAND) CDB for the controller flags.
pub fn innostor_cmd_nand(info: &InnostorInfo) -> [u8; 16] {
    let cdb1 = if info.flag_is903 || info.flag_916en_917 {
        5
    } else {
        4
    };
    let cdb3 = if info.flag_916en_917 { 0 } else { 2 };
    let cdb10 = if info.flag_is903 || info.flag_916en_917 {
        4
    } else {
        8
    };
    [
        0xFC, cdb1, 0x01, cdb3, 0, 0, 0, 0, 0x02, 0, cdb10, 0x05, b'N', b'A', b'N', b'D',
    ]
}

/// Format the 16-byte firmware response into ChipGenius's display string.
pub fn format_innostor_firmware(resp: &[u8]) -> Result<String, InnostorError> {
    if resp.len() < 4 {
        return Err(InnostorError::ShortResponse {
            context: "firmware",
            expected: 4,
            actual: resp.len(),
        });
    }
    Ok(format!(
        "F/W {:X}.{:02X}.{:02X}.{:02X}",
        resp[0], resp[1], resp[2], resp[3]
    ))
}

fn be32_from_bytes(bytes: [u8; 4]) -> u32 {
    u32::from_be_bytes(bytes)
}

/// Parse the 512-byte NAND response into flash IDs and CE/channel metadata.
pub fn parse_innostor_nand_response(
    resp: &[u8],
) -> Result<(Vec<Vec<u8>>, u32, u32), InnostorError> {
    if resp.len() < 16 {
        return Err(InnostorError::ShortResponse {
            context: "NAND",
            expected: 16,
            actual: resp.len(),
        });
    }
    let ce_count_raw = resp[1] as usize;
    if ce_count_raw == 0 || ce_count_raw > 16 {
        return Err(InnostorError::InvalidNandResponse);
    }
    let header_end = ce_count_raw + 2;
    if header_end > resp.len() {
        return Err(InnostorError::InvalidNandResponse);
    }
    // Header/record-marker check: bytes 4..ce_count+2 must be 0x03.
    if header_end > 4 && resp[4..header_end].iter().any(|b| *b != 0x03) {
        return Err(InnostorError::InvalidNandResponse);
    }
    let flag44 = resp
        .get(ce_count_raw + 4)
        .zip(resp.get(ce_count_raw + 5))
        .map(|(a, b)| a == b)
        .unwrap_or(false)
        && resp
            .get(ce_count_raw + 6)
            .zip(resp.get(ce_count_raw + 7))
            .map(|(a, b)| a == b)
            .unwrap_or(false);

    let stride = resp[0] as usize;
    let slot_count = if ce_count_raw > 4 { 8 } else { 4 };
    let mut a1_ids: Vec<Option<[u8; 4]>> = vec![None; slot_count];
    let mut a2_ids: Vec<Option<[u8; 4]>> = vec![None; slot_count];
    let mut flash_ids = Vec::new();

    for slot in 0..slot_count {
        let base = ce_count_raw + slot * stride * 16;
        let Some(id) = extract_innostor_id(resp, base, flag44) else {
            continue;
        };
        let a1 = be32_from_bytes([id[0], id[1], id[2], id[3]]);
        a1_ids[slot] = Some([id[0], id[1], id[2], id[3]]);
        // Group 2 is at base + 0x10; only needed for the dual-channel flag.
        if let Some(id2) = extract_innostor_id(resp, base + 0x10, flag44) {
            a2_ids[slot] = Some([id2[0], id2[1], id2[2], id2[3]]);
        }
        if slot == 0 || (slot < ce_count_raw && slot < 4) {
            flash_ids.push(id.to_vec());
        }
        let _ = a1;
    }
    if flash_ids.is_empty() {
        return Ok((Vec::new(), 0, 1));
    }
    let a1_first = a1_ids[0].ok_or(InnostorError::InvalidNandResponse)?;
    let first_masked = be32_from_bytes(a1_first) & 0x00FF_0000;
    let mut ce_count = 1u32;
    for slot in 1..slot_count.min(4) {
        if let Some(id) = a1_ids[slot] {
            if (be32_from_bytes(id) & 0x00FF_0000) == first_masked {
                ce_count += 1;
            }
        }
    }
    let channel_factor = if let Some(a2) = a2_ids[0] {
        if (be32_from_bytes(a2) & 0x00FF_0000) == first_masked {
            2
        } else {
            1
        }
    } else {
        1
    };
    Ok((flash_ids, ce_count, channel_factor))
}

/// Extract the 6-byte flash ID at a CE record base according to flag44.
fn extract_innostor_id(resp: &[u8], base: usize, flag44: bool) -> Option<[u8; 6]> {
    let offsets: [usize; 6] = if flag44 {
        [3, 4, 6, 8, 10, 12]
    } else {
        [3, 4, 5, 6, 7, 8]
    };
    let mut id = [0u8; 6];
    for (dst, off) in id.iter_mut().zip(offsets) {
        *dst = *resp.get(base + off)?;
    }
    if id.iter().all(|b| *b == 0x00) || id.iter().all(|b| *b == 0xFF) {
        return None;
    }
    Some(id)
}

/// Execute the Innostor probe sequence (INQU, firmware, optional NAND).
pub async fn probe_innostor<T: UsbTransport>(
    bot: &mut Bot,
    transport: &mut T,
    ep_out: u8,
    ep_in: u8,
) -> Result<InnostorProbe, InnostorError> {
    let inqu_resp = bot
        .command(
            transport,
            ep_out,
            ep_in,
            &INNOSTOR_CMD_INQU,
            None,
            INNOSTOR_INQU_LEN,
        )
        .await?;
    let info = parse_innostor_inqu_response(&inqu_resp)?;

    let mut firmware = None;
    if info.model != InnostorModel::Unknown {
        let fw_resp = bot
            .command(
                transport,
                ep_out,
                ep_in,
                &innostor_cmd_firmware(&info),
                None,
                INNOSTOR_FIRMWARE_LEN,
            )
            .await?;
        firmware = Some(format_innostor_firmware(&fw_resp)?);
    }

    let mut flash_ids = Vec::new();
    let mut ce_count = 0;
    let mut channel_factor = 1;
    if info.has_nand {
        let nand_resp = bot
            .command(
                transport,
                ep_out,
                ep_in,
                &innostor_cmd_nand(&info),
                None,
                INNOSTOR_NAND_LEN,
            )
            .await?;
        let (ids, ce, channel) = parse_innostor_nand_response(&nand_resp)?;
        flash_ids = ids;
        ce_count = ce;
        channel_factor = channel;
    }

    Ok(InnostorProbe {
        info,
        firmware,
        flash_ids,
        ce_count,
        channel_factor,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn inqu_response(code: &str) -> Vec<u8> {
        let mut data = vec![0u8; INNOSTOR_INQU_LEN];
        data[0] = 0x02;
        data[5] = 1; // record is at data-relative offset 6 + 4*1 = 10
        data[6..10].copy_from_slice(b"INQU");
        let record = &mut data[10..26];
        record[..8].copy_from_slice(b"Innostor");
        record[8] = code.len() as u8;
        record[9..9 + code.len()].copy_from_slice(code.as_bytes());
        data
    }

    #[test]
    fn parses_inqu_and_model_flags() {
        let info = parse_innostor_inqu_response(&inqu_response("IS902E")).unwrap();
        assert_eq!(info.controller_code, "IS902E");
        assert_eq!(info.controller_part, "IS902E-02");
        assert_eq!(info.model, InnostorModel::Is902e);
        assert!(info.even_first_byte);
        assert_eq!(innostor_cmd_firmware(&info)[1], 4, "non-IS903/IS917 uses 4");
    }

    #[test]
    fn parses_firmware_and_nand_records() {
        assert_eq!(
            format_innostor_firmware(&[0x1, 0x2A, 0x03, 0xFF]).unwrap(),
            "F/W 1.2A.03.FF"
        );
        // Build a compact synthetic NAND response: ce_count=1, resp[0]=stride=1.
        let mut resp = vec![0u8; INNOSTOR_NAND_LEN];
        resp[0] = 1;
        resp[1] = 1;
        resp[4] = 0x03;
        resp[5] = 0x03;
        resp[6] = 0x03;
        // CE0 base=1: bytes +3..+8 = ID 2C 64 44 B3 AA 55
        resp[1 + 3..1 + 9].copy_from_slice(&[0x2C, 0x64, 0x44, 0xB3, 0xAA, 0x55]);
        let (ids, ce, ch) = parse_innostor_nand_response(&resp).unwrap();
        assert_eq!(ids, vec![vec![0x2C, 0x64, 0x44, 0xB3, 0xAA, 0x55]]);
        assert_eq!(ce, 1);
        assert_eq!(ch, 1);
    }
}
