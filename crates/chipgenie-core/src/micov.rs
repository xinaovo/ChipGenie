#![forbid(unsafe_code)]
//! Micov / Maxio vendor-specific probe (MW8209, MXT6208, HUC...).

use std::fmt;

use crate::bot::{Bot, BotError};
use crate::transport::UsbTransport;

/// Command 1: controller/version info (512-byte response).
pub const MICOV_CMD_INFO: [u8; 16] = [0xD3, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0];
/// Command 2 template: read one CE slot (16-byte response); CDB[1] = CE index.
pub const MICOV_CMD_CE_PREFIX: [u8; 16] = [
    0xD6, 0x00, 0x90, 0x08, 0x00, 0x00, 0x01, 0x00, 0, 0, 0, 0, 0, 0, 0, 0,
];
/// Number of CE slots queried by ChipGenius (`idx = 0..4`).
pub const MICOV_CE_SLOTS: u8 = 4;

/// Error from Micov response parsing or probing.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum MicovError {
    /// Underlying BOT/transport failure.
    Bot(BotError),
    /// Response shorter than required.
    ShortResponse {
        context: &'static str,
        expected: usize,
        actual: usize,
    },
    /// Header/signature failed.
    InvalidSignature,
    /// No valid CE flash ID was found.
    NoFlashId,
}

impl fmt::Display for MicovError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            MicovError::Bot(err) => write!(f, "{err}"),
            MicovError::ShortResponse {
                context,
                expected,
                actual,
            } => write!(
                f,
                "short Micov {context} response: expected at least {expected} bytes, got {actual}"
            ),
            MicovError::InvalidSignature => write!(f, "invalid Micov info signature"),
            MicovError::NoFlashId => write!(f, "Micov returned no valid flash ID"),
        }
    }
}

impl std::error::Error for MicovError {}

impl From<BotError> for MicovError {
    fn from(value: BotError) -> Self {
        MicovError::Bot(value)
    }
}

/// Parsed controller info from command 1.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MicovInfo {
    /// Version string, e.g. `2.40`.
    pub version: String,
    /// Controller family byte (response data byte 5).
    pub controller_code: u8,
    /// Mapped part name, if known.
    pub controller_part: Option<String>,
}

/// Complete result of the Micov probe.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MicovProbe {
    /// Parsed controller info.
    pub info: MicovInfo,
    /// Valid 4-byte flash IDs (even bytes of the CE records).
    pub flash_ids: Vec<Vec<u8>>,
    /// Count of valid CE slots.
    pub ce_count: u32,
    /// 2 if the odd/even CE records match any pair, else 1.
    pub channel_factor: u32,
}

fn be32(bytes: [u8; 4]) -> u32 {
    u32::from_be_bytes(bytes)
}

fn ascii_char(byte: u8) -> char {
    if (0x20..=0x7E).contains(&byte) {
        byte as char
    } else {
        '?'
    }
}

fn map_model(version: &str, code: u8) -> Option<&'static str> {
    match version {
        "2.40" | "2.60" => match code {
            0 => Some("HUC2098"),
            1 | 3 => Some("MW8209(MXT6208E)"),
            2 => Some("HUC2009"),
            4 => Some("HUC2019"),
            5 => Some("HUC2018"),
            6 => Some("HUC1008"),
            7 => Some("MXT6208A"),
            _ => None,
        },
        "2.10" | "2.20" | "2.30" | "2.50" => match code {
            0 => Some("HUC2098"),
            1 => Some("MXT6208E"),
            2 => Some("HUC2009"),
            3 => Some("MXT8208"),
            4 => Some("HUC2019"),
            5 => Some("HUC2018"),
            6 => Some("HUC1008"),
            7 => Some("MXT6208A"),
            _ => None,
        },
        "2.80" | "2.b0" => match code {
            0 => Some("MW8229"),
            1 => Some("MW8269E"),
            2 => Some("MW8269"),
            3 => Some("MW8259"),
            _ => None,
        },
        "2.d0" if code == 7 => Some("MW8289"),
        "2.e0" if code == 7 => Some("MW6439"),
        "2.f0" if code == 0 => Some("MW8289E"),
        "3.00" if code == 3 => Some("MW8209"),
        _ => None,
    }
}

/// Parse command 1's 512-byte response.
pub fn parse_micov_info_response(resp: &[u8]) -> Result<MicovInfo, MicovError> {
    if resp.len() < 8 {
        return Err(MicovError::ShortResponse {
            context: "info",
            expected: 8,
            actual: resp.len(),
        });
    }
    if resp[0] != resp[2] || resp[1] != resp[3] {
        return Err(MicovError::InvalidSignature);
    }
    if be32([resp[4], resp[5], resp[6], resp[7]]) == 0 {
        return Err(MicovError::InvalidSignature);
    }
    let version = format!(
        "{}.{}{}",
        ascii_char(resp[4]),
        ascii_char(resp[6]),
        ascii_char(resp[7])
    );
    let controller_code = resp[5];
    let controller_part = map_model(&version, controller_code)
        .map(str::to_string)
        .or_else(|| {
            if version == "3.00" {
                Some(format!("MW8219-{controller_code:02X}"))
            } else {
                None
            }
        });
    Ok(MicovInfo {
        version,
        controller_code,
        controller_part,
    })
}

fn parse_ce_response(resp: &[u8]) -> Result<(u32, u32), MicovError> {
    if resp.len() < 8 {
        return Err(MicovError::ShortResponse {
            context: "CE",
            expected: 8,
            actual: resp.len(),
        });
    }
    let e = be32([resp[0], resp[2], resp[4], resp[6]]);
    let o = be32([resp[1], resp[3], resp[5], resp[7]]);
    Ok((e, o))
}

/// Execute the Micov probe sequence.
pub async fn probe_micov<T: UsbTransport>(
    bot: &mut Bot,
    transport: &mut T,
    ep_out: u8,
    ep_in: u8,
) -> Result<MicovProbe, MicovError> {
    // Command 1: 512-byte controller/version info.
    let info_resp = bot
        .command(transport, ep_out, ep_in, &MICOV_CMD_INFO, None, 512)
        .await?;
    let info = parse_micov_info_response(&info_resp)?;

    // Command 2: loop over four CE slots, each 16 bytes IN.
    let mut e_values = Vec::with_capacity(MICOV_CE_SLOTS as usize);
    let mut o_values = Vec::with_capacity(MICOV_CE_SLOTS as usize);
    for idx in 0..MICOV_CE_SLOTS {
        let mut cdb = MICOV_CMD_CE_PREFIX;
        cdb[1] = idx;
        let resp = bot
            .command(transport, ep_out, ep_in, &cdb, None, 16)
            .await?;
        let (e, o) = parse_ce_response(&resp)?;
        e_values.push(e);
        o_values.push(o);
    }

    let channel_factor = if e_values.iter().any(|e| o_values.iter().any(|o| e == o)) {
        2
    } else {
        1
    };
    let mut flash_ids = Vec::new();
    let mut ce_count = 0u32;
    for (idx, e) in e_values.iter().enumerate() {
        if *e != 0 && *e != 0xFFFF_FFFF {
            ce_count += 1;
            // Displayed token is Hex(E[idx]) = even response bytes in order.
            // We recover it from the stored numeric value (big-endian).
            let bytes = e.to_be_bytes();
            // E numeric was constructed from [data0, data2, data4, data6]
            // as a big-endian value, so its BE bytes are exactly those bytes.
            // Suppress unused warning for idx while keeping slot semantics.
            let _ = idx;
            flash_ids.push(bytes.to_vec());
        }
    }
    if ce_count == 0 {
        return Err(MicovError::NoFlashId);
    }
    Ok(MicovProbe {
        info,
        flash_ids,
        ce_count,
        channel_factor,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn info_resp(version: &[u8; 3], code: u8) -> Vec<u8> {
        let mut data = vec![0u8; 512];
        // simple matching signature bytes: data[0]==data[2], data[1]==data[3]
        data[0] = 0x00;
        data[2] = 0x00;
        data[1] = 0x78;
        data[3] = 0x78;
        data[4] = version[0];
        data[5] = code;
        data[6] = version[1];
        data[7] = version[2];
        data
    }

    #[test]
    fn parses_versions_and_model_tables() {
        let a = parse_micov_info_response(&info_resp(b"240", 1)).unwrap();
        assert_eq!(a.version, "2.40");
        assert_eq!(a.controller_code, 1);
        assert_eq!(a.controller_part.as_deref(), Some("MW8209(MXT6208E)"));

        let b = parse_micov_info_response(&info_resp(b"220", 3)).unwrap();
        assert_eq!(b.controller_part.as_deref(), Some("MXT8208"));

        let c = parse_micov_info_response(&info_resp(b"2b0", 2)).unwrap();
        assert_eq!(c.controller_part.as_deref(), Some("MW8269"));

        let d = parse_micov_info_response(&info_resp(b"300", 5)).unwrap();
        assert_eq!(d.controller_part.as_deref(), Some("MW8219-05"));

        assert_eq!(
            parse_micov_info_response(&[0u8; 7]),
            Err(MicovError::ShortResponse {
                context: "info",
                expected: 8,
                actual: 7
            })
        );
        let mut bad = info_resp(b"240", 1);
        bad[0] = 1;
        assert_eq!(
            parse_micov_info_response(&bad),
            Err(MicovError::InvalidSignature)
        );
    }

    #[test]
    fn parses_ce_record_even_and_odd_ids() {
        let resp = [0x11, 0xAA, 0x22, 0xBB, 0x33, 0xCC, 0x44, 0xDD];
        let (e, o) = parse_ce_response(&resp).unwrap();
        assert_eq!(e, 0x1122_3344);
        assert_eq!(e.to_be_bytes(), [0x11, 0x22, 0x33, 0x44]);
        assert_eq!(o, 0xAABB_CCDD);
    }
}
