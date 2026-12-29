#![forbid(unsafe_code)]
//! Alcor Micro vendor-specific detection protocol and chip-code mapping.

use std::fmt;

use crate::bot::{Bot, BotError};
use crate::transport::UsbTransport;

/// Vendor command A: identify controller chip.
pub const ALCOR_CMD_ID: [u8; 1] = [0x9A];
/// Vendor command B: read firmware revision.
pub const ALCOR_CMD_FIRMWARE: [u8; 8] = [0xFA, 0x0E, 0, 0, 0, 0, 0, 0];
/// Vendor command C: read flash IDs.
pub const ALCOR_CMD_FLASH: [u8; 8] = [0xFA, 0x00, 0, 0, 0, 0, 0, 0];
/// All three vendor commands use 512-byte IN transfers.
pub const ALCOR_RESPONSE_LEN: usize = 512;

/// Error from Alcor response parsing or probing.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum AlcorError {
    /// Underlying BOT/transport failure.
    Bot(BotError),
    /// Response shorter than required.
    ShortResponse {
        context: &'static str,
        expected: usize,
        actual: usize,
    },
    /// Command A marker bytes were not `A1`/`A2`/`A3`.
    InvalidSignature { b6: u8, b11: u8, b16: u8 },
}

impl fmt::Display for AlcorError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            AlcorError::Bot(err) => write!(f, "{err}"),
            AlcorError::ShortResponse {
                context,
                expected,
                actual,
            } => write!(
                f,
                "short Alcor {context} response: expected at least {expected} bytes, got {actual}"
            ),
            AlcorError::InvalidSignature { b6, b11, b16 } => write!(
                f,
                "invalid Alcor signature bytes: 0x{b6:02X} 0x{b11:02X} 0x{b16:02X}"
            ),
        }
    }
}

impl std::error::Error for AlcorError {}

impl From<BotError> for AlcorError {
    fn from(value: BotError) -> Self {
        AlcorError::Bot(value)
    }
}

/// Parsed controller identification from command A.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AlcorId {
    /// 16-bit chip code from response bytes 4..6.
    pub chip_code: u16,
    /// Mapped controller part name.
    pub part: String,
}

/// Parsed result of the complete Alcor probe sequence.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AlcorProbe {
    /// 16-bit chip code.
    pub chip_code: u16,
    /// Mapped controller part name.
    pub chip_part: String,
    /// 16-bit firmware value.
    pub firmware: u16,
    /// Valid 6-byte flash IDs found in command C's 8 blocks.
    pub flash_ids: Vec<[u8; 6]>,
}

/// Map an Alcor chip code to its controller part name.
pub fn alcor_chip_part(chip_code: u16) -> String {
    let name = match chip_code {
        0x7660 => "SC908L/AU6989L",
        0x7662 => "AU6998N",
        0xa101 => "AU3151",
        0xab41 => "SC908L/AU6989L",
        0xac43 => "AU9387",
        0xae42 => "AU6384",
        0xaf05 => "AU6384",
        0xba01 => "AU6983/FC8308",
        0xbb07 => "AU6984",
        0xbb09 => "AU6984",
        0xbc01 => "AU6986",
        0xbc07 => "AU6986",
        0xbd01 => "AU6988",
        0xbd02 => "AU6988/AU6986",
        0xbd05 => "AU6984/AU6988",
        0xca07 => "SC708AN/AU6987AN",
        0xca08 => "SC908AN/AU6989AN",
        0xca09 => "SC708AN/AU6987AN",
        0xcc01 => "SC908NL/AU6989NL",
        0xcd03 => "SC908/AU6989",
        0xce02 => "SC908(N)L/AU6989(N)L",
        0xcf02 => "SC908(N)L/AU6989(N)L",
        0xd002 => "SC908/AU6989",
        0xd203 => "SC508B(FC8508B)/AU6985B",
        0xd403 => "SC508B(FC8508B)/AU6985B",
        0xddb8 => "SC908 <Special>",
        0xdddc => "SC908N <Special>",
        0xe001 => "SC908/AU6989",
        0xe204 => "SC908AN(L)/AU6989AN(L)",
        0xe302 => "SC908AN(L)/AU6989AN(L)",
        0xe304 => "SC908AN(L)/AU6989AN(L)",
        0xe306 => "SC908AN/AU6989AN",
        0xe505 => "SC908SN/AU6989SN",
        0xe509 => "SC908SN/AU6989SN",
        0xe50b => "AU6989SN/AU6989ANL",
        0xe50e => "SC908SN/AU6989SN",
        0xe512 => "SC908SN/AU6989SN",
        0xe802 => "SC908SN/AU6989SN",
        0xeb02 => "SC908SN/AU6989SN",
        0xec05 => "AU6989SN-GT",
        0xec07 => "AU6989SN-GT",
        0xef00 => "AU6989SNL",
        0xef01 => "AU6989SN-GTA",
        0xf101 => "AU6989SNL-B",
        0xf204 => "AU6989SN-GTB",
        0xf206 => "AU6989SN-GTB",
        0xf401 => "AU3150",
        0xf402 => "AU3150C",
        0xf500 => "AU6989SN-GTC",
        0xf502 => "AU6989SN-GTC",
        0xf700 => "AU6989SN-GTD",
        0xf800 => "AU6989SN-GTE",
        0xf880 => "AU6989SN-GTE",
        0xf8c0 => "AU6989SN-GTE",
        0xf980 => "AU6989SN-GTF",
        0xfa80 => "AU6989SN-GTF",
        _ => return format!("Unknown(0x{chip_code:04X})"),
    };
    name.to_string()
}

/// Map a flash ID vendor byte to a flash vendor name.
///
/// Mirrors ChipGenius's NAND vendor table (`0x425dfb`).
pub fn alcor_flash_vendor(first_byte: u8) -> &'static str {
    match first_byte {
        0x98 => "KIOXIA",
        0x2C => "Micron",
        0xAD => "SK hynix",
        0xEC => "Samsung",
        0x45 => "SanDisk",
        0x89 => "Intel",
        0x20 => "ST",
        0x07 => "Renesas",
        0xC1 | 0x51 => "Infineon",
        0xEF => "Winbond",
        0x01 => "Spansion",
        0x92 | 0x7F | 0xBF | 0xC8 => "PSMC",
        0x9B => "YMTC",
        0xC2 => "MXIC",
        0xB5 => "Spectek",
        0xF8 => "DoSilicon",
        0x4A => "SMIC",
        _ => "Unknown",
    }
}

/// Parse command A's 512-byte ID response.
pub fn parse_alcor_id_response(resp: &[u8]) -> Result<AlcorId, AlcorError> {
    if resp.len() < 17 {
        return Err(AlcorError::ShortResponse {
            context: "ID",
            expected: 17,
            actual: resp.len(),
        });
    }
    if resp[6] != 0xA1 || resp[11] != 0xA2 || resp[16] != 0xA3 {
        return Err(AlcorError::InvalidSignature {
            b6: resp[6],
            b11: resp[11],
            b16: resp[16],
        });
    }
    let chip_code = u16::from_be_bytes([resp[4], resp[5]]);
    Ok(AlcorId {
        chip_code,
        part: alcor_chip_part(chip_code),
    })
}

/// Parse command B's firmware response (bytes 6..8 big-endian).
pub fn parse_alcor_firmware_response(resp: &[u8]) -> Result<u16, AlcorError> {
    if resp.len() < 8 {
        return Err(AlcorError::ShortResponse {
            context: "firmware",
            expected: 8,
            actual: resp.len(),
        });
    }
    Ok(u16::from_be_bytes([resp[6], resp[7]]))
}

/// Parse command C's 512-byte flash response into valid 6-byte flash IDs.
pub fn parse_alcor_flash_response(resp: &[u8]) -> Result<Vec<[u8; 6]>, AlcorError> {
    if resp.len() < ALCOR_RESPONSE_LEN {
        return Err(AlcorError::ShortResponse {
            context: "flash",
            expected: ALCOR_RESPONSE_LEN,
            actual: resp.len(),
        });
    }
    let mut ids = Vec::new();
    for block in resp[..ALCOR_RESPONSE_LEN].as_chunks::<16>().0 {
        let candidate = &block[..6];
        let all_ff = candidate.iter().all(|byte| *byte == 0xFF);
        let all_00 = candidate.iter().all(|byte| *byte == 0x00);
        if !all_ff && !all_00 {
            let mut id = [0u8; 6];
            id.copy_from_slice(candidate);
            ids.push(id);
        }
    }
    Ok(ids)
}

/// Format a 6-byte flash ID as uppercase hex.
pub fn flash_id_hex(id: &[u8; 6]) -> String {
    hex::encode_upper(id)
}

/// Run the full Alcor vendor command sequence through BOT.
pub async fn probe_alcor<T: UsbTransport>(
    bot: &mut Bot,
    transport: &mut T,
    ep_out: u8,
    ep_in: u8,
) -> Result<AlcorProbe, AlcorError> {
    let id_response = bot
        .command(
            transport,
            ep_out,
            ep_in,
            &ALCOR_CMD_ID,
            None,
            ALCOR_RESPONSE_LEN,
        )
        .await?;
    let id = parse_alcor_id_response(&id_response)?;

    let firmware_response = bot
        .command(
            transport,
            ep_out,
            ep_in,
            &ALCOR_CMD_FIRMWARE,
            None,
            ALCOR_RESPONSE_LEN,
        )
        .await?;
    let firmware = parse_alcor_firmware_response(&firmware_response)?;

    let flash_response = bot
        .command(
            transport,
            ep_out,
            ep_in,
            &ALCOR_CMD_FLASH,
            None,
            ALCOR_RESPONSE_LEN,
        )
        .await?;
    let flash_ids = parse_alcor_flash_response(&flash_response)?;

    Ok(AlcorProbe {
        chip_code: id.chip_code,
        chip_part: id.part,
        firmware,
        flash_ids,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn padded_512(prefix: &[u8]) -> Vec<u8> {
        let mut data = vec![0u8; 512];
        data[..prefix.len()].copy_from_slice(prefix);
        data
    }

    fn captured_id_response() -> Vec<u8> {
        let bytes = [
            0x00, 0x78, 0x08, 0x00, 0xef, 0x01, 0xa1, 0x00, 0x00, 0x00, 0x00, 0xa2, 0x00, 0x00,
            0x00, 0x00, 0xa3, 0x00, 0x01, 0xa4, 0x00, 0x00, 0x00, 0x00, 0x00, 0xa5, 0x00, 0x00,
            0x00, 0x00, 0x00, 0x01, 0xa6, 0x00, 0x00, 0xa7, 0x00, 0x00, 0xa8, 0x01, 0xa9, 0x00,
            0x00, 0xaa, 0x01, 0xcc, 0x00, 0xab, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x01, 0x00,
            0x50, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
        ];
        padded_512(&bytes)
    }

    fn captured_firmware_response() -> Vec<u8> {
        let bytes = [
            0x00, 0x00, 0x98, 0x01, 0x04, 0x02, 0xfa, 0x00, 0x4a, 0xef, 0x01, 0xcc, 0x01, 0x40,
            0x00, 0x00, 0x4a, 0x00, 0x00, 0x40, 0x22, 0x00, 0x0c, 0x00, 0x00, 0x00, 0x00, 0x00,
            0x00, 0x00, 0x00, 0x00, 0x4f, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
            0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x48, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
            0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x4e, 0x00, 0x00, 0x00, 0x00, 0x00,
            0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
        ];
        padded_512(&bytes)
    }

    fn captured_flash_response() -> Vec<u8> {
        let mut data = vec![0u8; 512];
        let block0 = [
            0x98, 0xde, 0x94, 0x93, 0x76, 0x50, 0xfd, 0xe4, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
            0x90, 0x90,
        ];
        data[..16].copy_from_slice(&block0);
        for block in 1..8 {
            data[block * 16..block * 16 + 6].copy_from_slice(&[0xFF; 6]);
        }
        data
    }

    #[test]
    fn parses_captured_id_vector() {
        let id = parse_alcor_id_response(&captured_id_response()).unwrap();
        assert_eq!(id.chip_code, 0xEF01);
        assert_eq!(id.part, "AU6989SN-GTA");
        assert_eq!(alcor_chip_part(0xEF01), "AU6989SN-GTA");
    }

    #[test]
    fn rejects_bad_id_signatures_and_short_responses() {
        let mut resp = captured_id_response();
        resp[11] = 0;
        assert_eq!(
            parse_alcor_id_response(&resp),
            Err(AlcorError::InvalidSignature {
                b6: 0xA1,
                b11: 0x00,
                b16: 0xA3
            })
        );
        assert!(matches!(
            parse_alcor_id_response(&resp[..16]),
            Err(AlcorError::ShortResponse { .. })
        ));
    }

    #[test]
    fn parses_captured_firmware_vector() {
        let firmware = parse_alcor_firmware_response(&captured_firmware_response()).unwrap();
        assert_eq!(format!("{firmware:04X}"), "FA00");
        assert!(matches!(
            parse_alcor_firmware_response(&[0u8; 7]),
            Err(AlcorError::ShortResponse { .. })
        ));
    }

    #[test]
    fn parses_captured_flash_vector() {
        let ids = parse_alcor_flash_response(&captured_flash_response()).unwrap();
        assert_eq!(ids, vec![[0x98, 0xDE, 0x94, 0x93, 0x76, 0x50]]);
        assert_eq!(flash_id_hex(&ids[0]), "98DE94937650");
    }

    #[test]
    fn ignores_zero_and_ff_flash_blocks_and_accepts_multiple() {
        let mut resp = captured_flash_response();
        // Block 1 all 0x00 should stay invalid.
        resp[16..22].copy_from_slice(&[0; 6]);
        // Block 2 becomes a second valid flash ID.
        resp[32..38].copy_from_slice(&[0x2C, 0x64, 0x44, 0xB3, 0xAA, 0x55]);
        let ids = parse_alcor_flash_response(&resp).unwrap();
        assert_eq!(ids.len(), 2);
        assert_eq!(flash_id_hex(&ids[1]), "2C6444B3AA55");
        assert!(matches!(
            parse_alcor_flash_response(&resp[..511]),
            Err(AlcorError::ShortResponse { .. })
        ));
    }

    #[test]
    fn chip_code_table_and_unknowns() {
        assert_eq!(alcor_chip_part(0x7660), "SC908L/AU6989L");
        assert_eq!(alcor_chip_part(0xba01), "AU6983/FC8308");
        assert_eq!(alcor_chip_part(0xe50b), "AU6989SN/AU6989ANL");
        assert_eq!(alcor_chip_part(0xf880), "AU6989SN-GTE");
        assert_eq!(alcor_chip_part(0xfa80), "AU6989SN-GTF");
        assert_eq!(alcor_chip_part(0x1234), "Unknown(0x1234)");

        assert_eq!(alcor_flash_vendor(0x98), "KIOXIA");
        assert_eq!(alcor_flash_vendor(0x2C), "Micron");
        assert_eq!(alcor_flash_vendor(0xAD), "SK hynix");
        assert_eq!(alcor_flash_vendor(0xEC), "Samsung");
        assert_eq!(alcor_flash_vendor(0x45), "SanDisk");
        assert_eq!(alcor_flash_vendor(0x89), "Intel");
        assert_eq!(alcor_flash_vendor(0x20), "ST");
        assert_eq!(alcor_flash_vendor(0xEF), "Winbond");
        assert_eq!(alcor_flash_vendor(0x9B), "YMTC");
        assert_eq!(alcor_flash_vendor(0xC2), "MXIC");
        assert_eq!(alcor_flash_vendor(0xF8), "DoSilicon");
        assert_eq!(alcor_flash_vendor(0xB5), "Spectek");
        assert_eq!(alcor_flash_vendor(0x00), "Unknown");
        assert_eq!(alcor_flash_vendor(0xFF), "Unknown");
    }
}
