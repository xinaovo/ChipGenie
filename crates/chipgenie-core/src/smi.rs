#![forbid(unsafe_code)]
//! Silicon Motion (SMI) vendor-specific probe (SM325x / SM326x / SM328x).

use std::fmt;

use crate::bot::{Bot, BotError};
use crate::transport::UsbTransport;

/// Command 1: `F0 04 ... 01` (16-byte CDB, 512-byte response).
pub const SMI_CMD_1: [u8; 16] = [0xF0, 0x04, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0x01, 0, 0, 0, 0];
/// Command 2: `F0 20 ... 01 07` (SM325x path, 512-byte response).
pub const SMI_CMD_2: [u8; 16] = [0xF0, 0x20, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0x01, 0x07, 0, 0, 0];
/// Command 3: `F0 2A ... 01` (fallback model path, 512-byte response).
pub const SMI_CMD_3: [u8; 16] = [0xF0, 0x2A, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0x01, 0, 0, 0, 0];
/// Command 4: `F0 06 ... 01` (newer SM326/SM327/SM328 flash path, 512 bytes).
pub const SMI_CMD_4: [u8; 16] = [0xF0, 0x06, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0x01, 0, 0, 0, 0];
/// SMI responses are 512 bytes.
pub const SMI_RESPONSE_LEN: usize = 512;

/// Error from SMI parsing/probing.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SmiError {
    /// Underlying BOT/transport failure.
    Bot(BotError),
    /// Response shorter than required.
    ShortResponse {
        context: &'static str,
        expected: usize,
        actual: usize,
    },
    /// Model string did not validate as an `SM...` controller.
    InvalidResponse,
}

impl fmt::Display for SmiError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            SmiError::Bot(err) => write!(f, "{err}"),
            SmiError::ShortResponse {
                context,
                expected,
                actual,
            } => write!(
                f,
                "short SMI {context} response: expected at least {expected} bytes, got {actual}"
            ),
            SmiError::InvalidResponse => write!(f, "invalid SMI controller model response"),
        }
    }
}

impl std::error::Error for SmiError {}

impl From<BotError> for SmiError {
    fn from(value: BotError) -> Self {
        SmiError::Bot(value)
    }
}

/// Parsed SMI identity.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SmiInfo {
    /// Controller model string after ChipGenius normalisations.
    pub model: String,
    /// Version string from response offset `0x190` (18 bytes trimmed).
    pub version: String,
}

/// Complete result of the SMI probe.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SmiProbe {
    /// Controller identity.
    pub info: SmiInfo,
    /// Flash IDs (4 or 6 bytes each).
    pub flash_ids: Vec<Vec<u8>>,
    /// CE count.
    pub ce_count: u32,
    /// Channel factor (1 or 2).
    pub channel_factor: u32,
}

fn trim_at_zero(bytes: &[u8]) -> String {
    let end = bytes.iter().position(|b| *b == 0).unwrap_or(bytes.len());
    String::from_utf8_lossy(&bytes[..end]).trim().to_string()
}

fn normalize_model(model: &str) -> String {
    match model {
        "SM3257ENLTAA" => "SM3257ENLT".to_string(),
        "SM3257ENLTBA" => "SM3257ENBA".to_string(),
        "SM3280BB" => "SM3281BB".to_string(),
        "SM3269AB" => "SM3268AB".to_string(),
        other => other.to_string(),
    }
}

/// Parse the model (offset 0x1ae, 8 bytes) and version (offset 0x190, 18 bytes)
/// fields from a call-1/call-3 response.
pub fn parse_smi_model_fields(resp: &[u8]) -> Result<(String, String), SmiError> {
    if resp.len() < 0x1AE + 16 {
        return Err(SmiError::ShortResponse {
            context: "model fields",
            expected: 0x1AE + 16,
            actual: resp.len(),
        });
    }
    let model = trim_at_zero(&resp[0x1AE..0x1AE + 16]);
    let version = trim_at_zero(&resp[0x190..0x190 + 18]);
    Ok((model, version))
}

fn fallback_model(resp: &[u8]) -> String {
    let start = if resp.get(0x4D..0x4F) == Some(b"SM") {
        0x4D
    } else if resp.get(0x2E..0x30) == Some(b"SM") {
        0x2E
    } else {
        return String::new();
    };
    let mut out = String::new();
    let end = 0x5B.min(resp.len().saturating_sub(1));
    for &b in resp.iter().take(end + 1).skip(start) {
        if b == 0 || b == b' ' {
            break;
        }
        out.push(b as char);
    }
    out
}

#[derive(Default)]
struct IdSet {
    primary: Vec<(u32, u16)>,
    secondary: Vec<(u32, u16)>,
}

fn be32_at(resp: &[u8], off: usize) -> Option<u32> {
    let b = resp.get(off..off + 4)?;
    Some(u32::from_be_bytes([b[0], b[1], b[2], b[3]]))
}

fn be16_at(resp: &[u8], off: usize) -> Option<u16> {
    let b = resp.get(off..off + 2)?;
    Some(u16::from_be_bytes([b[0], b[1]]))
}

fn parse_smi_call2(resp: &[u8], model: &str) -> Result<(Vec<Vec<u8>>, u32, u32), SmiError> {
    if resp.len() < 0x100 {
        return Err(SmiError::ShortResponse {
            context: "call2",
            expected: 0x100,
            actual: resp.len(),
        });
    }
    let mut set = IdSet::default();
    if model.starts_with("SM3257AA") {
        for i in 0..4 {
            let b = ((resp[0x20 + i] as u32) << 24)
                | ((resp[0x30 + i] as u32) << 16)
                | ((resp[0x40 + i] as u32) << 8)
                | resp[0x50 + i] as u32;
            let d = ((resp[0x60 + i] as u16) << 8) | resp[0x70 + i] as u16;
            let c = ((resp[0x28 + i] as u32) << 24)
                | ((resp[0x38 + i] as u32) << 16)
                | ((resp[0x48 + i] as u32) << 8)
                | resp[0x58 + i] as u32;
            let a = ((resp[0x68 + i] as u16) << 8) | resp[0x78 + i] as u16;
            set.primary.push((b, d));
            set.secondary.push((c, a));
        }
    } else if model.starts_with("SM3254") {
        for i in 0..8 {
            set.primary.push((
                be32_at(resp, 0x30 + 0x10 * i).ok_or(SmiError::InvalidResponse)?,
                be16_at(resp, 0x34 + 0x10 * i).ok_or(SmiError::InvalidResponse)?,
            ));
            set.secondary.push((
                be32_at(resp, 0xB0 + 0x10 * i).ok_or(SmiError::InvalidResponse)?,
                be16_at(resp, 0xB4 + 0x10 * i).ok_or(SmiError::InvalidResponse)?,
            ));
        }
    } else {
        for i in 0..4 {
            let base = 0x20 + 0x10 * i;
            set.primary.push((
                be32_at(resp, base).ok_or(SmiError::InvalidResponse)?,
                be16_at(resp, base + 4).ok_or(SmiError::InvalidResponse)?,
            ));
            set.primary.push((
                be32_at(resp, base + 8).ok_or(SmiError::InvalidResponse)?,
                be16_at(resp, base + 0xC).ok_or(SmiError::InvalidResponse)?,
            ));
            let b2 = 0x60 + 0x10 * i;
            set.secondary.push((
                be32_at(resp, b2).ok_or(SmiError::InvalidResponse)?,
                be16_at(resp, b2 + 4).ok_or(SmiError::InvalidResponse)?,
            ));
            set.secondary.push((
                be32_at(resp, b2 + 8).ok_or(SmiError::InvalidResponse)?,
                be16_at(resp, b2 + 0xC).ok_or(SmiError::InvalidResponse)?,
            ));
        }
    }
    Ok(finish_smi_ids(&set))
}

fn parse_smi_call4(resp: &[u8], model: &str) -> Result<(Vec<Vec<u8>>, u32, u32), SmiError> {
    if resp.len() < 0x100 {
        return Err(SmiError::ShortResponse {
            context: "call4",
            expected: 0x100,
            actual: resp.len(),
        });
    }
    let mut set = IdSet::default();
    if model.starts_with("SM326") || model.starts_with("SM327") || model.starts_with("SM328") {
        let slots = if model.starts_with("SM3261") { 4 } else { 8 };
        for i in 0..slots {
            let base = 0x30 + 0x20 * i;
            set.primary.push((
                be32_at(resp, base).ok_or(SmiError::InvalidResponse)?,
                be16_at(resp, base + 4).ok_or(SmiError::InvalidResponse)?,
            ));
            set.secondary.push((
                be32_at(resp, base + 0x10).ok_or(SmiError::InvalidResponse)?,
                be16_at(resp, base + 0x14).ok_or(SmiError::InvalidResponse)?,
            ));
        }
    } else {
        // Layout B4: 4-byte primary at 0x30+0x10*i, secondary at 0xb0+0x10*i.
        for i in 0..4 {
            let primary = be32_at(resp, 0x30 + 0x10 * i).ok_or(SmiError::InvalidResponse)?;
            let secondary = be32_at(resp, 0xB0 + 0x10 * i).ok_or(SmiError::InvalidResponse)?;
            set.primary.push((primary, 0));
            set.secondary.push((secondary, 0));
        }
    }
    // Layout B4 has no suffix bytes copied; drop zero suffixes for display.
    let has_suffix =
        model.starts_with("SM326") || model.starts_with("SM327") || model.starts_with("SM328");
    if !has_suffix {
        let ids: Vec<Vec<u8>> = set
            .primary
            .iter()
            .filter(|(id, _)| *id != 0 && *id != 0xFFFF_FFFF)
            .map(|(id, _)| id.to_be_bytes().to_vec())
            .collect();
        let ce = count_ce(&set);
        let ch = channel_factor(&set);
        return Ok((ids, ce, ch));
    }
    Ok(finish_smi_ids(&set))
}

fn count_ce(set: &IdSet) -> u32 {
    let Some((first, _)) = set.primary.first() else {
        return 0;
    };
    if *first == 0 || (*first & 0x00FF_0000) == 0x00FF_0000 {
        return 0;
    }
    let mask = *first & 0x00FF_0000;
    let mut count = 1u32;
    for (id, _) in set.primary.iter().skip(1) {
        if (*id & 0x00FF_0000) == mask {
            count += 1;
        }
    }
    count
}

fn channel_factor(set: &IdSet) -> u32 {
    let (Some((first, _)), Some((second, _))) = (set.primary.first(), set.secondary.first()) else {
        return 1;
    };
    if (*first != 0) && (*first & 0x00FF_0000) == (*second & 0x00FF_0000) {
        2
    } else {
        1
    }
}

fn is_valid_smi_id(id: u32, suffix: u16) -> bool {
    let high = id & 0xFF00_0000;
    id != 0 && id != 0xFFFF_FFFF && high != 0 && high != 0xFF00_0000 && suffix != 0xFFFF
}

fn finish_smi_ids(set: &IdSet) -> (Vec<Vec<u8>>, u32, u32) {
    let Some((first, _)) = set.primary.first() else {
        return (Vec::new(), 0, 1);
    };
    if *first == 0 || (*first & 0x00FF_0000) == 0x00FF_0000 {
        return (Vec::new(), 0, 1);
    }
    let ce = count_ce(set);
    let ch = channel_factor(set);
    let mut ids = Vec::new();
    for (id, suffix) in &set.primary {
        if !is_valid_smi_id(*id, *suffix) {
            continue;
        }
        let prefix = id.to_be_bytes();
        let suffix_bytes = suffix.to_be_bytes();
        let mut all = [0u8; 6];
        all[..4].copy_from_slice(&prefix);
        all[4..].copy_from_slice(&suffix_bytes);
        let candidate = all.to_vec();
        // Multiple CE slots can repeat the same NAND ID; report it once and
        // let CE/channel counters describe the multiplicity.
        if !ids.contains(&candidate) {
            ids.push(candidate);
        }
    }
    (ids, ce, ch)
}

/// Execute the SMI probe sequence.
pub async fn probe_smi<T: UsbTransport>(
    bot: &mut Bot,
    transport: &mut T,
    ep_out: u8,
    ep_in: u8,
) -> Result<SmiProbe, SmiError> {
    let resp1 = bot
        .command(transport, ep_out, ep_in, &SMI_CMD_1, None, SMI_RESPONSE_LEN)
        .await?;
    let (mut model, mut version) = parse_smi_model_fields(&resp1)?;
    if model.starts_with("SM") {
        if model == "SM325AB" {
            model = "SM325AC".to_string();
        }
        let resp2 = bot
            .command(transport, ep_out, ep_in, &SMI_CMD_2, None, SMI_RESPONSE_LEN)
            .await?;
        let (flash_ids, ce_count, channel_factor) = parse_smi_call2(&resp2, &model)?;
        return Ok(SmiProbe {
            info: SmiInfo { model, version },
            flash_ids,
            ce_count,
            channel_factor,
        });
    }

    // Fallback model path: use compact model from call-1 response, then call 3.
    model = fallback_model(&resp1);
    let resp3 = bot
        .command(transport, ep_out, ep_in, &SMI_CMD_3, None, SMI_RESPONSE_LEN)
        .await?;
    let (model3, version3) = parse_smi_model_fields(&resp3)?;
    version = version3;
    if model.is_empty() {
        model = model3;
    }
    if !model.starts_with("SM") {
        return Err(SmiError::InvalidResponse);
    }
    model = normalize_model(&model);
    let resp4 = bot
        .command(transport, ep_out, ep_in, &SMI_CMD_4, None, SMI_RESPONSE_LEN)
        .await?;
    let (flash_ids, ce_count, channel_factor) = parse_smi_call4(&resp4, &model)?;
    Ok(SmiProbe {
        info: SmiInfo { model, version },
        flash_ids,
        ce_count,
        channel_factor,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn field_response(model: &str, version: &str) -> Vec<u8> {
        let mut resp = vec![0u8; SMI_RESPONSE_LEN];
        let m = model.as_bytes();
        resp[0x1AE..0x1AE + m.len().min(16)].copy_from_slice(&m[..m.len().min(16)]);
        let v = version.as_bytes();
        resp[0x190..0x190 + v.len().min(18)].copy_from_slice(&v[..v.len().min(18)]);
        resp
    }

    #[test]
    fn parses_model_and_version_fields() {
        let resp = field_response("SM3268AB", "1.00");
        let (model, version) = parse_smi_model_fields(&resp).unwrap();
        assert_eq!(model, "SM3268AB");
        assert_eq!(version, "1.00");
        assert!(parse_smi_model_fields(&[0u8; 10]).is_err());
    }

    #[test]
    fn parses_call4_sm328_layout() {
        let resp = field_response("SM3268AB", "1.00");
        let (ids, ce, ch) = parse_smi_call4(&resp, "SM3268AB").unwrap();
        // All-zero primary IDs are skipped.
        assert!(ids.is_empty());
        assert_eq!(ce, 0);
        assert_eq!(ch, 1);
    }

    #[test]
    fn parses_captured_sm3267ae_call4_layout() {
        let mut resp = vec![0u8; SMI_RESPONSE_LEN];
        // Four CE slots repeat the same 6-byte NAND ID.
        for slot in 0..4 {
            let base = 0x30 + 0x20 * slot;
            resp[base..base + 6].copy_from_slice(&[0x98, 0xD7, 0xA0, 0x32, 0x76, 0xD6]);
        }
        // Observed tail slot contains an erased-looking ID ending in FFFF.
        resp[0x110..0x116].copy_from_slice(&[0x48, 0x1D, 0xFF, 0xFF, 0xFF, 0xFF]);
        let (ids, ce, ch) = parse_smi_call4(&resp, "SM3267AE").unwrap();
        assert_eq!(ids, vec![vec![0x98, 0xD7, 0xA0, 0x32, 0x76, 0xD6]]);
        assert_eq!(ce, 4);
        assert_eq!(ch, 1);
    }

    #[test]
    fn parses_call2_sm3257aa_layout() {
        let mut resp = vec![0u8; SMI_RESPONSE_LEN];
        // B[0] = bytes at 0x20,0x30,0x40,0x50 = 2C 64 44 B3
        resp[0x20] = 0x2C;
        resp[0x30] = 0x64;
        resp[0x40] = 0x44;
        resp[0x50] = 0xB3;
        resp[0x60] = 0xAA;
        resp[0x70] = 0x55;
        let (ids, ce, ch) = parse_smi_call2(&resp, "SM3257AA").unwrap();
        assert_eq!(ids[0], vec![0x2C, 0x64, 0x44, 0xB3, 0xAA, 0x55]);
        assert_eq!(ce, 1);
        assert_eq!(ch, 1);
    }
}
