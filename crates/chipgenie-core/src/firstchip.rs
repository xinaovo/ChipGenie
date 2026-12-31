#![forbid(unsafe_code)]
//! FirstChip (FC1178/FC1179/FC2199/FC2279/FC3379/ZC3270/ZC3271/ZC3281)
//! vendor-specific SCSI probe.
//!
//! Supported command sequences:
//! - USB 2.0 info: `F1 01 00 ... 00 A0` (16-byte CDB, 512 bytes IN) — magic
//!   signature `[0x1A, 0x2B, 0x3C, 0x4D]` at `resp[0x20..0x24]` and ASCII tag
//!   at `resp[0x28..0x38]`.
//! - USB 2.0 sub-version query: `F1 00 00 ... 00 B2` (16-byte CDB, 512 bytes
//!   IN) — distinguishes revision variants via `resp[0]` (`1` or `3`).
//! - USB 3.0 info: `F1 00 00 00 40 ... 00 A0` (16-byte CDB, 512 bytes IN) —
//!   NUL-terminated ASCII tag at `resp[0x00..0x10]` (`FC3281`, `FC3281B`,
//!   `FC3281C`, etc.).
//! - Flash ID read: `F1 00 00 ... 00 A1` (16-byte CDB, 512 bytes IN) — flash
//!   IDs at stride `0x10` (`resp[0x10*i .. 0x10*i+4]`).

use std::fmt;

use crate::bot::{Bot, BotError};
use crate::transport::UsbTransport;

/// USB 2.0 controller identity command (16-byte CDB, 512 bytes IN).
pub const FIRSTCHIP_CMD_INFO: [u8; 16] = [
    0xF1, 0x01, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0xA0,
];
/// USB 3.0 controller identity command (16-byte CDB, 512 bytes IN).
pub const FIRSTCHIP_CMD_U3_INFO: [u8; 16] = [
    0xF1, 0x00, 0x00, 0x00, 0x40, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0xA0,
];
/// Sub-version query distinguishing FC1179AB / FC2279 / FC2279S variants.
pub const FIRSTCHIP_CMD_SUBVERSION: [u8; 16] = [
    0xF1, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0xB2,
];
/// Flash ID read command (16-byte CDB, 512 bytes IN).
pub const FIRSTCHIP_CMD_FLASH: [u8; 16] = [
    0xF1, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0xA1,
];
/// All FirstChip commands transfer 512 bytes IN.
pub const FIRSTCHIP_RESPONSE_LEN: usize = 512;
/// Magic signature at offset `0x20` of the USB 2.0 info response.
pub const FIRSTCHIP_SIGNATURE: [u8; 4] = [0x1A, 0x2B, 0x3C, 0x4D];

/// Error from FirstChip parsing or probing.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum FirstChipError {
    /// Underlying BOT/transport failure.
    Bot(BotError),
    /// Response shorter than required.
    ShortResponse {
        context: &'static str,
        expected: usize,
        actual: usize,
    },
    /// Signature bytes did not match a known FirstChip controller response.
    InvalidSignature,
}

impl fmt::Display for FirstChipError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            FirstChipError::Bot(err) => write!(f, "{err}"),
            FirstChipError::ShortResponse {
                context,
                expected,
                actual,
            } => write!(
                f,
                "short FirstChip {context} response: expected at least {expected} bytes, got {actual}"
            ),
            FirstChipError::InvalidSignature => {
                write!(f, "invalid FirstChip controller signature")
            }
        }
    }
}

impl std::error::Error for FirstChipError {}

impl From<BotError> for FirstChipError {
    fn from(value: BotError) -> Self {
        FirstChipError::Bot(value)
    }
}

/// Parsed FirstChip controller identity.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FirstChipInfo {
    /// Raw ASCII model tag from the controller response.
    pub raw_tag: String,
    /// Mapped controller part name.
    pub controller_part: String,
}

/// Complete result of the FirstChip probe.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FirstChipProbe {
    /// Controller identity.
    pub info: FirstChipInfo,
    /// Valid 4-byte flash IDs.
    pub flash_ids: Vec<Vec<u8>>,
    /// Number of matching CE slots.
    pub ce_count: u32,
    /// Channel factor (1 = single, 2 = dual).
    pub channel_factor: u32,
}

fn trim_at_nul(bytes: &[u8]) -> String {
    let end = bytes.iter().position(|b| *b == 0).unwrap_or(bytes.len());
    String::from_utf8_lossy(&bytes[..end]).trim().to_string()
}

/// Return true when a USB 2.0 tag should be refined using `FIRSTCHIP_CMD_SUBVERSION`.
pub fn needs_subversion_query(tag: &str) -> bool {
    matches!(
        tag,
        "chipY 2017"
            | "first 2017"
            | "first 2019"
            | "twochip 2018"
            | "zerochip 2018"
            | "FcNetac 2019"
            | "abcd"
            | "chipYC2019"
            | "chipYD2022"
    )
}

/// Refine a FirstChip USB 2.0 controller model using byte `0` of the
/// `FIRSTCHIP_CMD_SUBVERSION` (`F1 00 ... B2`) response.
pub fn refine_firstchip_model(tag: &str, base_model: &str, sub_byte: u8) -> String {
    match (tag, sub_byte) {
        ("chipYD2022", 3) => "FC2279S".to_string(),
        (_, 1) if needs_subversion_query(tag) && tag != "chipYD2022" => "FC1179AB".to_string(),
        (_, 3) if needs_subversion_query(tag) && tag != "chipYD2022" => "FC2279".to_string(),
        _ => base_model.to_string(),
    }
}

/// Parse FirstChip USB 2.0 command 1's 512-byte response.
pub fn parse_firstchip_info_response(resp: &[u8]) -> Result<FirstChipInfo, FirstChipError> {
    if resp.len() < 0x38 {
        return Err(FirstChipError::ShortResponse {
            context: "info",
            expected: 0x38,
            actual: resp.len(),
        });
    }
    if resp[0x20..0x24] != FIRSTCHIP_SIGNATURE {
        return Err(FirstChipError::InvalidSignature);
    }
    let raw_tag = trim_at_nul(&resp[0x28..0x38]);
    let controller_part = map_firstchip_model(&raw_tag);
    Ok(FirstChipInfo {
        raw_tag,
        controller_part,
    })
}

/// Parse FirstChip USB 3.0 identity response (`F1 00 00 00 40 ... A0`).
pub fn parse_firstchip_u3_info_response(resp: &[u8]) -> Result<FirstChipInfo, FirstChipError> {
    if resp.len() < 0x10 {
        return Err(FirstChipError::ShortResponse {
            context: "U3 info",
            expected: 0x10,
            actual: resp.len(),
        });
    }
    let raw_tag = trim_at_nul(&resp[..0x10]);
    let controller_part = match raw_tag.as_str() {
        "FC3281" => "FC3379/ZC3281AA".to_string(),
        "FC3281B" => "FC3379/ZC3281AB".to_string(),
        "FC3281C" => "FC3379/ZC3281BC".to_string(),
        other
            if other.starts_with("FC3281")
                || other.starts_with("FC3379")
                || other.starts_with("ZC3281") =>
        {
            other.to_string()
        }
        _ => return Err(FirstChipError::InvalidSignature),
    };
    Ok(FirstChipInfo {
        raw_tag,
        controller_part,
    })
}

fn map_firstchip_model(tag: &str) -> String {
    match tag {
        "chipY 2017" | "first 2017" | "first 2019" | "twochip 2018" | "FcNetac 2019" | "abcd" => {
            return "FC1179".to_string();
        }
        "chipYB2019" => return "FC1179S".to_string(),
        "chipYC2019" => return "FC1179AB/FC2279".to_string(),
        "chipYD2022" | "FC2279S" => return "FC2279S".to_string(),
        "chipYE2022" => return "FC2199S".to_string(),
        "zerochip 2018" => return "ZC3270".to_string(),
        "ZchipA2020" => return "ZC3270AA".to_string(),
        "ZchipB2020" => return "ZC3271".to_string(),
        _ => {}
    }

    if tag.starts_with("chip") {
        let variant = tag.get(4..5).unwrap_or("");
        let year = tag.get(6..10).unwrap_or("");
        if variant == "X" {
            return "FC1178E".to_string();
        }
        if variant == "Y" {
            return match year {
                "2016" => "FC1178BC".to_string(),
                "2017" => "FC1179".to_string(),
                _ => format!("FirstChip({tag})"),
            };
        }
    } else if tag.starts_with("zerochip") {
        let year = tag.get(9..13).unwrap_or("");
        if year == "2018" {
            return "ZC3270".to_string();
        }
        return format!("ZeroChip({tag})");
    } else if tag.starts_with("Zchip") {
        return format!("ZeroChip({tag})");
    }
    if tag.is_empty() {
        "Unknown".to_string()
    } else {
        tag.to_string()
    }
}

/// Parse FirstChip flash response (`F1 00 ... A1`).
pub fn parse_firstchip_flash_response(
    resp: &[u8],
) -> Result<(Vec<Vec<u8>>, u32, u32), FirstChipError> {
    if resp.len() < 0x80 {
        return Err(FirstChipError::ShortResponse {
            context: "flash",
            expected: 0x80,
            actual: resp.len(),
        });
    }
    let mut ids = Vec::new();
    let mut valid_slots = Vec::new();
    for slot in 0..8usize {
        let base = slot * 0x10;
        let id = &resp[base..base + 4];
        let all_zero = id.iter().all(|b| *b == 0x00);
        let all_ff = id.iter().all(|b| *b == 0xFF);
        if !all_zero && !all_ff {
            valid_slots.push([id[0], id[1], id[2], id[3]]);
            let candidate = id.to_vec();
            if !ids.contains(&candidate) {
                ids.push(candidate);
            }
        }
    }
    let ce_count = valid_slots.len() as u32;
    Ok((ids, ce_count, 1))
}

/// Execute the FirstChip probe sequence, preferring the read-only `F1 00 00 00 40 ... A0`
/// command first so USB 3.0 controllers (FC3379/ZC3281) never receive USB 2.0-only
/// `F1 01 ... A0`, `F1 00 ... B2`, or `F1 00 ... A1` commands that can leave them in a
/// non-operational state.
pub async fn probe_firstchip_with_speed<T: UsbTransport>(
    bot: &mut Bot,
    transport: &mut T,
    ep_out: u8,
    ep_in: u8,
    is_superspeed: bool,
) -> Result<FirstChipProbe, FirstChipError> {
    let first_err = match bot
        .command(
            transport,
            ep_out,
            ep_in,
            &FIRSTCHIP_CMD_U3_INFO,
            None,
            FIRSTCHIP_RESPONSE_LEN,
        )
        .await
    {
        Ok(resp) => {
            if let Ok(info) = parse_firstchip_u3_info_response(&resp) {
                return Ok(FirstChipProbe {
                    info,
                    flash_ids: Vec::new(),
                    ce_count: 0,
                    channel_factor: 1,
                });
            }
            if let Ok(mut info) = parse_firstchip_info_response(&resp) {
                if needs_subversion_query(&info.raw_tag) {
                    if let Ok(sub_resp) = bot
                        .command(
                            transport,
                            ep_out,
                            ep_in,
                            &FIRSTCHIP_CMD_SUBVERSION,
                            None,
                            FIRSTCHIP_RESPONSE_LEN,
                        )
                        .await
                    {
                        if let Some(&sub_byte) = sub_resp.first() {
                            info.controller_part = refine_firstchip_model(
                                &info.raw_tag,
                                &info.controller_part,
                                sub_byte,
                            );
                        }
                    }
                }
                let flash_resp = bot
                    .command(
                        transport,
                        ep_out,
                        ep_in,
                        &FIRSTCHIP_CMD_FLASH,
                        None,
                        FIRSTCHIP_RESPONSE_LEN,
                    )
                    .await?;
                let (flash_ids, ce_count, channel_factor) =
                    parse_firstchip_flash_response(&flash_resp)?;
                return Ok(FirstChipProbe {
                    info,
                    flash_ids,
                    ce_count,
                    channel_factor,
                });
            }
            None
        }
        Err(err) => Some(err),
    };

    if is_superspeed {
        return Err(match first_err {
            Some(err) => FirstChipError::Bot(err),
            None => FirstChipError::InvalidSignature,
        });
    }

    let info_resp = bot
        .command(
            transport,
            ep_out,
            ep_in,
            &FIRSTCHIP_CMD_INFO,
            None,
            FIRSTCHIP_RESPONSE_LEN,
        )
        .await?;
    let mut info = parse_firstchip_info_response(&info_resp)?;

    if needs_subversion_query(&info.raw_tag) {
        if let Ok(sub_resp) = bot
            .command(
                transport,
                ep_out,
                ep_in,
                &FIRSTCHIP_CMD_SUBVERSION,
                None,
                FIRSTCHIP_RESPONSE_LEN,
            )
            .await
        {
            if let Some(&sub_byte) = sub_resp.first() {
                info.controller_part =
                    refine_firstchip_model(&info.raw_tag, &info.controller_part, sub_byte);
            }
        }
    }

    let flash_resp = bot
        .command(
            transport,
            ep_out,
            ep_in,
            &FIRSTCHIP_CMD_FLASH,
            None,
            FIRSTCHIP_RESPONSE_LEN,
        )
        .await?;
    let (flash_ids, ce_count, channel_factor) = parse_firstchip_flash_response(&flash_resp)?;

    Ok(FirstChipProbe {
        info,
        flash_ids,
        ce_count,
        channel_factor,
    })
}

/// Execute the FirstChip probe sequence without a USB speed hint.
pub async fn probe_firstchip<T: UsbTransport>(
    bot: &mut Bot,
    transport: &mut T,
    ep_out: u8,
    ep_in: u8,
) -> Result<FirstChipProbe, FirstChipError> {
    probe_firstchip_with_speed(bot, transport, ep_out, ep_in, false).await
}

#[cfg(test)]
mod tests {
    use super::*;

    fn info_resp(tag: &str) -> Vec<u8> {
        let mut resp = vec![0u8; FIRSTCHIP_RESPONSE_LEN];
        resp[0x20..0x24].copy_from_slice(&FIRSTCHIP_SIGNATURE);
        let bytes = tag.as_bytes();
        resp[0x28..0x28 + bytes.len().min(16)].copy_from_slice(&bytes[..bytes.len().min(16)]);
        resp
    }

    fn u3_info_resp(tag: &str) -> Vec<u8> {
        let mut resp = vec![0u8; FIRSTCHIP_RESPONSE_LEN];
        let bytes = tag.as_bytes();
        resp[..bytes.len().min(16)].copy_from_slice(&bytes[..bytes.len().min(16)]);
        resp
    }

    #[test]
    fn parses_firstchip_models_and_signature() {
        assert_eq!(
            parse_firstchip_info_response(&info_resp("chipX_2015"))
                .unwrap()
                .controller_part,
            "FC1178E"
        );
        assert_eq!(
            parse_firstchip_info_response(&info_resp("chipY_2016"))
                .unwrap()
                .controller_part,
            "FC1178BC"
        );
        assert_eq!(
            parse_firstchip_info_response(&info_resp("chipY_2017"))
                .unwrap()
                .controller_part,
            "FC1179"
        );
        assert_eq!(
            parse_firstchip_info_response(&info_resp("chipY 2017"))
                .unwrap()
                .controller_part,
            "FC1179"
        );
        assert_eq!(
            parse_firstchip_info_response(&info_resp("chipYB2019"))
                .unwrap()
                .controller_part,
            "FC1179S"
        );
        assert_eq!(
            parse_firstchip_info_response(&info_resp("chipYC2019"))
                .unwrap()
                .controller_part,
            "FC1179AB/FC2279"
        );
        assert_eq!(
            parse_firstchip_info_response(&info_resp("chipYD2022"))
                .unwrap()
                .controller_part,
            "FC2279S"
        );
        assert_eq!(
            parse_firstchip_info_response(&info_resp("chipYE2022"))
                .unwrap()
                .controller_part,
            "FC2199S"
        );
        assert_eq!(
            parse_firstchip_info_response(&info_resp("FC2279S"))
                .unwrap()
                .controller_part,
            "FC2279S"
        );
        assert_eq!(
            parse_firstchip_info_response(&info_resp("zerochip_2018"))
                .unwrap()
                .controller_part,
            "ZC3270"
        );
        assert_eq!(
            parse_firstchip_info_response(&info_resp("zerochip 2018"))
                .unwrap()
                .controller_part,
            "ZC3270"
        );
        assert_eq!(
            parse_firstchip_info_response(&info_resp("ZchipA2020"))
                .unwrap()
                .controller_part,
            "ZC3270AA"
        );
        assert_eq!(
            parse_firstchip_info_response(&info_resp("ZchipB2020"))
                .unwrap()
                .controller_part,
            "ZC3271"
        );
        assert_eq!(
            parse_firstchip_info_response(&[0u8; FIRSTCHIP_RESPONSE_LEN]),
            Err(FirstChipError::InvalidSignature)
        );
    }

    #[test]
    fn refines_models_with_subversion_byte() {
        assert_eq!(refine_firstchip_model("chipYC2019", "FC1179AB/FC2279", 1), "FC1179AB");
        assert_eq!(refine_firstchip_model("chipYC2019", "FC1179AB/FC2279", 3), "FC2279");
        assert_eq!(refine_firstchip_model("chipY 2017", "FC1179", 1), "FC1179AB");
        assert_eq!(refine_firstchip_model("chipYD2022", "FC2279S", 3), "FC2279S");
        assert_eq!(refine_firstchip_model("chipYE2022", "FC2199S", 1), "FC2199S");
    }

    #[test]
    fn parses_firstchip_u3_models() {
        assert_eq!(
            parse_firstchip_u3_info_response(&u3_info_resp("FC3281"))
                .unwrap()
                .controller_part,
            "FC3379/ZC3281AA"
        );
        assert_eq!(
            parse_firstchip_u3_info_response(&u3_info_resp("FC3281B"))
                .unwrap()
                .controller_part,
            "FC3379/ZC3281AB"
        );
        assert_eq!(
            parse_firstchip_u3_info_response(&u3_info_resp("FC3281C"))
                .unwrap()
                .controller_part,
            "FC3379/ZC3281BC"
        );
        assert_eq!(
            parse_firstchip_u3_info_response(&u3_info_resp("UNKNOWN")),
            Err(FirstChipError::InvalidSignature)
        );
    }

    #[test]
    fn parses_firstchip_flash_slots_and_dedups() {
        let mut resp = vec![0u8; FIRSTCHIP_RESPONSE_LEN];
        resp[0x10..0x14].copy_from_slice(&[0x98, 0xDE, 0x94, 0x93]);
        resp[0x20..0x24].copy_from_slice(&[0x98, 0xDE, 0x94, 0x93]);
        resp[0x30..0x34].copy_from_slice(&[0xFF; 4]);
        let (ids, ce, ch) = parse_firstchip_flash_response(&resp).unwrap();
        assert_eq!(ids, vec![vec![0x98, 0xDE, 0x94, 0x93]]);
        assert_eq!(ce, 2);
        assert_eq!(ch, 1);
    }

    struct RecordingTransport {
        responses: std::collections::VecDeque<Vec<u8>>,
        cdbs: Vec<Vec<u8>>,
    }

    impl RecordingTransport {
        fn new(responses: Vec<Vec<u8>>) -> Self {
            Self {
                responses: responses.into(),
                cdbs: Vec::new(),
            }
        }
    }

    impl UsbTransport for RecordingTransport {
        async fn control_in(
            &mut self,
            _request: crate::transport::ControlInRequest,
        ) -> Result<Vec<u8>, crate::transport::TransportError> {
            Err(crate::transport::TransportError::Unsupported("control".into()))
        }

        async fn bulk_out(
            &mut self,
            _endpoint: u8,
            data: &[u8],
        ) -> Result<(), crate::transport::TransportError> {
            if data.len() == 31 && data[14] as usize <= 16 {
                let len = data[14] as usize;
                self.cdbs.push(data[15..15 + len].to_vec());
            }
            Ok(())
        }

        async fn bulk_in(
            &mut self,
            _endpoint: u8,
            _len: usize,
        ) -> Result<Vec<u8>, crate::transport::TransportError> {
            self.responses
                .pop_front()
                .ok_or_else(|| crate::transport::TransportError::Io("empty".into()))
        }
    }

    fn csw(tag: u32) -> Vec<u8> {
        let mut out = Vec::with_capacity(13);
        out.extend_from_slice(&crate::bot::CSW_SIGNATURE.to_le_bytes());
        out.extend_from_slice(&tag.to_le_bytes());
        out.extend_from_slice(&0u32.to_le_bytes());
        out.push(0);
        out
    }

    fn block_on<F: std::future::Future>(future: F) -> F::Output {
        let mut future = std::pin::pin!(future);
        let mut cx = std::task::Context::from_waker(std::task::Waker::noop());
        match future.as_mut().poll(&mut cx) {
            std::task::Poll::Ready(value) => value,
            std::task::Poll::Pending => panic!("unexpected pending"),
        }
    }

    #[test]
    fn u3_probe_only_sends_read_only_u3_info_command() {
        let mut transport = RecordingTransport::new(vec![u3_info_resp("FC3281B"), csw(1)]);
        let mut bot = Bot::new();
        let probe =
            block_on(probe_firstchip_with_speed(&mut bot, &mut transport, 1, 0x82, true)).unwrap();
        assert_eq!(probe.info.controller_part, "FC3379/ZC3281AB");
        assert!(probe.flash_ids.is_empty());
        assert_eq!(transport.cdbs, vec![FIRSTCHIP_CMD_U3_INFO.to_vec()]);
    }

    #[test]
    fn u3_detected_on_usb2_port_skips_legacy_flash_and_info_commands() {
        let mut transport = RecordingTransport::new(vec![u3_info_resp("FC3281"), csw(1)]);
        let mut bot = Bot::new();
        let probe =
            block_on(probe_firstchip_with_speed(&mut bot, &mut transport, 1, 0x82, false)).unwrap();
        assert_eq!(probe.info.controller_part, "FC3379/ZC3281AA");
        assert_eq!(transport.cdbs, vec![FIRSTCHIP_CMD_U3_INFO.to_vec()]);
    }

    #[test]
    fn superspeed_non_matching_response_does_not_fall_back_to_u2_commands() {
        let mut transport =
            RecordingTransport::new(vec![vec![0u8; FIRSTCHIP_RESPONSE_LEN], csw(1)]);
        let mut bot = Bot::new();
        let err = block_on(probe_firstchip_with_speed(
            &mut bot,
            &mut transport,
            1,
            0x82,
            true,
        ))
        .unwrap_err();
        assert_eq!(err, FirstChipError::InvalidSignature);
        assert_eq!(transport.cdbs, vec![FIRSTCHIP_CMD_U3_INFO.to_vec()]);
    }
}
