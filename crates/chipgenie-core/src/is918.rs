#![forbid(unsafe_code)]
//! IS918 / IS919 (Innostor / ASolid) vendor probes.
//!
//! `IS918`, `IS918M`, `IS918M_GA`, and `IS818` originated with Innostor
//! Technology Corp.; later `IS918-EN`, `IS918-ENX`, `IS818-EN`, and `IS919`
//! variants are produced by ASolid Technology Co., Ltd. The legacy `BW`/`BWSE`
//! tags are internal codenames used by this controller family.
//!
//! Supported command sequences:
//! - IS918_BW (extended-INQUIRY `SPECF`/`BWSE1`):
//!   single 16-byte CDB `E0 10 06 90 00 0E 00 00 01 00 8A A3 05 80 F8 FF`,
//!   512 bytes IN.
//! - IS918M_GA (extended-INQUIRY `BWSE2`):
//!   1. `CA 00 ... 00 41 53` (16-byte CDB, 512 bytes IN) — `"13008"` prefix.
//!   2. `CA 0F 00 01 ... 00 41 53` (16-byte CDB, 512 bytes IN) — flash IDs.
//! - ASolid IS918-EN / IS918-ENX / IS818-EN / IS919 (extended-INQUIRY `ASolid`):
//!   - `E3 <page> 00 ... 00 41 53` (16-byte CDB, 512 bytes IN) — page 0 holds
//!     model discriminators at `0x6A` (`0x33` -> `IS918-ENX`) and `0x57`
//!     (`0xA1` -> `IS818-EN`), plus NAND type at `0x56`.

use std::fmt;

use crate::bot::{Bot, BotError};
use crate::transport::UsbTransport;

/// IS918_BW command (16-byte CDB, 512 bytes IN).
pub const IS918_BW_CMD: [u8; 16] = [
    0xE0, 0x10, 0x06, 0x90, 0x00, 0x0E, 0x00, 0x00, 0x01, 0x00, 0x8A, 0xA3, 0x05, 0x80, 0xF8, 0xFF,
];
/// IS918M_GA command 1: controller/firmware info (16-byte CDB, 512 bytes IN).
pub const IS918M_GA_CMD_INFO: [u8; 16] = [
    0xCA, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, b'A', b'S',
];
/// IS918M_GA command 2: flash IDs (16-byte CDB, 512 bytes IN).
pub const IS918M_GA_CMD_FLASH: [u8; 16] = [
    0xCA, 0x0F, 0x00, 0x01, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, b'A', b'S',
];
/// Build an `E3 <page> ... "AS"` info-page read command (16-byte CDB, 512 bytes IN).
pub const fn is918_info_page_cdb(page: u8) -> [u8; 16] {
    [
        0xE3, page, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, b'A',
        b'S',
    ]
}
/// Transfer length used by IS918 probes.
pub const IS918_RESPONSE_LEN: usize = 512;

/// Error from IS918 parsing or probing.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Is918Error {
    /// Underlying BOT/transport failure.
    Bot(BotError),
    /// Response shorter than required.
    ShortResponse {
        context: &'static str,
        expected: usize,
        actual: usize,
    },
    /// Response did not match an IS918/IS919 signature.
    InvalidResponse,
}

impl fmt::Display for Is918Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Is918Error::Bot(err) => write!(f, "{err}"),
            Is918Error::ShortResponse {
                context,
                expected,
                actual,
            } => write!(
                f,
                "short IS918 {context} response: expected at least {expected} bytes, got {actual}"
            ),
            Is918Error::InvalidResponse => write!(f, "invalid IS918 controller response"),
        }
    }
}

impl std::error::Error for Is918Error {}

impl From<BotError> for Is918Error {
    fn from(value: BotError) -> Self {
        Is918Error::Bot(value)
    }
}

/// Complete result of an IS918 / IS919 probe.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Is918Probe {
    /// Controller vendor (`"Innostor"` for legacy IS918/IS918M_GA, `"ASolid"` for EN/ENX/IS919).
    pub controller_vendor: &'static str,
    /// Controller model string (e.g. `IS918M`, `C203A`, `IS918M_GA`, `IS918-EN`, `IS918-ENX`, `IS818-EN`, `IS919`).
    pub controller_part: String,
    /// Optional firmware string (`F/W ...`).
    pub firmware: Option<String>,
    /// Valid 6-byte flash IDs.
    pub flash_ids: Vec<Vec<u8>>,
    /// Number of valid CE slots.
    pub ce_count: u32,
    /// Channel factor (1 = single, 2 = dual).
    pub channel_factor: u32,
}

fn trim_at_nul(bytes: &[u8]) -> String {
    let end = bytes.iter().position(|b| *b == 0).unwrap_or(bytes.len());
    String::from_utf8_lossy(&bytes[..end]).trim().to_string()
}

fn valid_id6(bytes: &[u8]) -> bool {
    !bytes.iter().all(|b| *b == 0x00) && !bytes.iter().all(|b| *b == 0xFF)
}

/// Return true when an extended INQUIRY response with `ASolid` at `0x28..0x2E`
/// identifies an `IS919` controller.
pub fn is_is919_extended_inquiry(response: &[u8]) -> bool {
    if response.get(0x28..0x2E) != Some(b"ASolid") {
        return false;
    }
    response.get(0x2E) == Some(&0x02)
        || (response.get(0x26) == Some(&0x23) && response.get(0x27) == Some(&0x01))
}

/// Parse the 512-byte response of `E3 00 ... "AS"` for ASolid IS918-EN/ENX/IS818-EN/IS919.
///
/// Returns `(controller_part, nand_type)`.
pub fn parse_is918_asolid_page0(
    page0: &[u8],
    is_is919: bool,
) -> Result<(String, Option<&'static str>), Is918Error> {
    if page0.len() < 0x6B {
        return Err(Is918Error::ShortResponse {
            context: "ASolid page0",
            expected: 0x6B,
            actual: page0.len(),
        });
    }
    let model = if is_is919 {
        "IS919"
    } else if page0[0x6A] == 0x33 {
        "IS918-ENX"
    } else if page0[0x57] == 0xA1 {
        "IS818-EN"
    } else {
        "IS918-EN"
    };
    let nand_type = match page0[0x56] {
        1 => Some("SLC"),
        2 => Some("MLC"),
        4 => Some("TLC"),
        8 => Some("QLC"),
        _ => None,
    };
    Ok((model.to_string(), nand_type))
}

/// Parse the 512-byte response of the IS918_BW command (`0x4ba5a3`).
pub fn parse_is918_bw_response(resp: &[u8]) -> Result<Is918Probe, Is918Error> {
    if resp.len() < 0xA0 {
        return Err(Is918Error::ShortResponse {
            context: "BW",
            expected: 0xA0,
            actual: resp.len(),
        });
    }
    let mut model = trim_at_nul(&resp[0x80..0x88]);
    if model.is_empty() {
        return Err(Is918Error::InvalidResponse);
    }
    model = model
        .replace("BW_825C", "C203A")
        .replace("BW-C301A", "IS918M");
    let fw_raw = trim_at_nul(&resp[0x90..0xA0]);
    let firmware = if fw_raw.is_empty() {
        None
    } else {
        Some(format!("F/W {fw_raw}"))
    };

    let mut flash_ids = Vec::new();
    let mut valid_count = 0u32;
    for i in 0..4usize {
        let base = 0x10 * i;
        let id = &resp[base..base + 6];
        if valid_id6(id) {
            valid_count += 1;
            let candidate = id.to_vec();
            if !flash_ids.contains(&candidate) {
                flash_ids.push(candidate);
            }
        }
    }

    Ok(Is918Probe {
        controller_vendor: "Innostor",
        controller_part: model,
        firmware,
        flash_ids,
        ce_count: valid_count,
        channel_factor: 1,
    })
}

/// Parse the 512-byte command-1 info response of IS918M_GA (`0x4c7601`).
pub fn parse_is918m_ga_info(resp: &[u8]) -> Result<(String, Option<String>), Is918Error> {
    if resp.len() < 0x10 {
        return Err(Is918Error::ShortResponse {
            context: "GA info",
            expected: 0x10,
            actual: resp.len(),
        });
    }
    let prefix = trim_at_nul(&resp[0..5]);
    if prefix != "13008" {
        return Err(Is918Error::InvalidResponse);
    }
    let version = trim_at_nul(&resp[0..0x10]);
    let model = if version.starts_with("13008B") {
        "IS918M_GA(BootROM)"
    } else if version.starts_with("13008S") {
        "IS918M_GA"
    } else {
        "Unknown"
    };
    let firmware = if version.is_empty() {
        None
    } else {
        Some(format!("F/W {version}"))
    };
    Ok((model.to_string(), firmware))
}

/// Parse the 512-byte command-2 flash response of IS918M_GA (`0x4c7601`).
pub fn parse_is918m_ga_flash(resp: &[u8]) -> Result<(Vec<Vec<u8>>, u32, u32), Is918Error> {
    if resp.len() < 0x20 {
        return Err(Is918Error::ShortResponse {
            context: "GA flash",
            expected: 0x20,
            actual: resp.len(),
        });
    }
    let mut flash_ids = Vec::new();
    let mut valid_count = 0u32;
    for i in 0..4usize {
        let base = 0x08 * i;
        let id = &resp[base..base + 6];
        if valid_id6(id) {
            valid_count += 1;
            let candidate = id.to_vec();
            if !flash_ids.contains(&candidate) {
                flash_ids.push(candidate);
            }
        }
    }
    Ok((flash_ids, valid_count, 1))
}

/// Execute the IS918_BW probe (`0x4ba5a3`).
pub async fn probe_is918_bw<T: UsbTransport>(
    bot: &mut Bot,
    transport: &mut T,
    ep_out: u8,
    ep_in: u8,
) -> Result<Is918Probe, Is918Error> {
    let resp = bot
        .command(
            transport,
            ep_out,
            ep_in,
            &IS918_BW_CMD,
            None,
            IS918_RESPONSE_LEN,
        )
        .await?;
    parse_is918_bw_response(&resp)
}

/// Execute the IS918M_GA probe (`0x4c7601`).
pub async fn probe_is918m_ga<T: UsbTransport>(
    bot: &mut Bot,
    transport: &mut T,
    ep_out: u8,
    ep_in: u8,
) -> Result<Is918Probe, Is918Error> {
    let info_resp = bot
        .command(
            transport,
            ep_out,
            ep_in,
            &IS918M_GA_CMD_INFO,
            None,
            IS918_RESPONSE_LEN,
        )
        .await?;
    let (controller_part, firmware) = parse_is918m_ga_info(&info_resp)?;

    let flash_resp = bot
        .command(
            transport,
            ep_out,
            ep_in,
            &IS918M_GA_CMD_FLASH,
            None,
            IS918_RESPONSE_LEN,
        )
        .await?;
    let (flash_ids, ce_count, channel_factor) = parse_is918m_ga_flash(&flash_resp)?;

    Ok(Is918Probe {
        controller_vendor: "Innostor",
        controller_part,
        firmware,
        flash_ids,
        ce_count,
        channel_factor,
    })
}

/// Execute the ASolid IS918-EN / IS918-ENX / IS818-EN / IS919 probe.
pub async fn probe_is918_asolid<T: UsbTransport>(
    bot: &mut Bot,
    transport: &mut T,
    ep_out: u8,
    ep_in: u8,
    is_is919: bool,
) -> Result<Is918Probe, Is918Error> {
    let controller_part = if is_is919 {
        "IS919".to_string()
    } else {
        let page0 = bot
            .command(
                transport,
                ep_out,
                ep_in,
                &is918_info_page_cdb(0),
                None,
                IS918_RESPONSE_LEN,
            )
            .await?;
        parse_is918_asolid_page0(&page0, false)?.0
    };

    let firmware = bot
        .command(
            transport,
            ep_out,
            ep_in,
            &IS918M_GA_CMD_INFO,
            None,
            IS918_RESPONSE_LEN,
        )
        .await
        .ok()
        .and_then(|resp| {
            let ver = trim_at_nul(&resp[..resp.len().min(0x10)]);
            if ver.is_empty() || !ver.bytes().all(|b| b.is_ascii_graphic()) {
                None
            } else {
                Some(format!("F/W {ver}"))
            }
        });

    let (flash_ids, ce_count, channel_factor) = bot
        .command(
            transport,
            ep_out,
            ep_in,
            &IS918M_GA_CMD_FLASH,
            None,
            IS918_RESPONSE_LEN,
        )
        .await
        .ok()
        .and_then(|resp| parse_is918m_ga_flash(&resp).ok())
        .unwrap_or_else(|| (Vec::new(), 0, 1));

    Ok(Is918Probe {
        controller_vendor: "ASolid",
        controller_part,
        firmware,
        flash_ids,
        ce_count,
        channel_factor,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_is918_bw_models_and_flash_ids() {
        let mut resp = vec![0u8; IS918_RESPONSE_LEN];
        resp[0x00..0x06].copy_from_slice(&[0x98, 0xDE, 0x94, 0x93, 0x76, 0x50]);
        resp[0x10..0x16].copy_from_slice(&[0x98, 0xDE, 0x94, 0x93, 0x76, 0x50]);
        resp[0x80..0x88].copy_from_slice(b"BW-C301A");
        resp[0x90..0x97].copy_from_slice(b"1.00.01");

        let probe = parse_is918_bw_response(&resp).unwrap();
        assert_eq!(probe.controller_vendor, "Innostor");
        assert_eq!(probe.controller_part, "IS918M");
        assert_eq!(probe.firmware.as_deref(), Some("F/W 1.00.01"));
        assert_eq!(probe.ce_count, 2);
        assert_eq!(probe.flash_ids, vec![vec![0x98, 0xDE, 0x94, 0x93, 0x76, 0x50]]);

        resp[0x80..0x88].copy_from_slice(b"BW_825C\0");
        assert_eq!(parse_is918_bw_response(&resp).unwrap().controller_part, "C203A");
    }

    #[test]
    fn parses_is918m_ga_info_and_flash() {
        let mut info = vec![0u8; IS918_RESPONSE_LEN];
        info[..10].copy_from_slice(b"13008S1234");
        let (model, fw) = parse_is918m_ga_info(&info).unwrap();
        assert_eq!(model, "IS918M_GA");
        assert_eq!(fw.as_deref(), Some("F/W 13008S1234"));

        info[..10].copy_from_slice(b"13008B0001");
        assert_eq!(
            parse_is918m_ga_info(&info).unwrap().0,
            "IS918M_GA(BootROM)"
        );

        let mut flash = vec![0u8; IS918_RESPONSE_LEN];
        flash[0..6].copy_from_slice(&[0x2C, 0xA4, 0x08, 0x32, 0xA1, 0x04]);
        let (ids, ce, ch) = parse_is918m_ga_flash(&flash).unwrap();
        assert_eq!(ids, vec![vec![0x2C, 0xA4, 0x08, 0x32, 0xA1, 0x04]]);
        assert_eq!(ce, 1);
        assert_eq!(ch, 1);
    }

    #[test]
    fn parses_asolid_is918_en_enx_is818_and_is919() {
        let mut page0 = vec![0u8; IS918_RESPONSE_LEN];
        page0[0x56] = 4;
        assert_eq!(
            parse_is918_asolid_page0(&page0, false).unwrap(),
            ("IS918-EN".to_string(), Some("TLC"))
        );

        page0[0x57] = 0xA1;
        page0[0x56] = 2;
        assert_eq!(
            parse_is918_asolid_page0(&page0, false).unwrap(),
            ("IS818-EN".to_string(), Some("MLC"))
        );

        page0[0x6A] = 0x33;
        page0[0x56] = 1;
        assert_eq!(
            parse_is918_asolid_page0(&page0, false).unwrap(),
            ("IS918-ENX".to_string(), Some("SLC"))
        );

        assert_eq!(
            parse_is918_asolid_page0(&page0, true).unwrap().0,
            "IS919"
        );

        let mut ext = vec![0u8; 0x40];
        ext[0x28..0x2E].copy_from_slice(b"ASolid");
        assert!(!is_is919_extended_inquiry(&ext));
        ext[0x2E] = 2;
        assert!(is_is919_extended_inquiry(&ext));

        let mut ext2 = vec![0u8; 0x40];
        ext2[0x28..0x2E].copy_from_slice(b"ASolid");
        ext2[0x26] = 0x23;
        ext2[0x27] = 0x01;
        assert!(is_is919_extended_inquiry(&ext2));
    }
}
