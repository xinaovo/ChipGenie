#![forbid(unsafe_code)]
//! USB Bulk-Only Transport (BOT) framing and the SCSI commands used for mass
//! storage probing.

use std::fmt;

use crate::transport::{TransportError, UsbTransport};

/// CBW packet signature (`USBC` little-endian).
pub const CBW_SIGNATURE: u32 = 0x4342_5355;
/// CSW packet signature (`USBS` little-endian).
pub const CSW_SIGNATURE: u32 = 0x5342_5355;
/// `bmCBWFlags` value for data-IN commands.
pub const FLAG_DATA_IN: u8 = 0x80;
/// `bmCBWFlags` value for data-OUT (or no-data) commands.
pub const FLAG_DATA_OUT: u8 = 0x00;
/// CBW fixed size.
pub const CBW_LEN: usize = 31;
/// CSW fixed size.
pub const CSW_LEN: usize = 13;
/// Standard INQUIRY allocation length.
pub const INQUIRY_LEN: usize = 36;
/// Allocation length used by ChipGenius's extended INQUIRY vendor probe.
pub const EXTENDED_INQUIRY_ALLOCATION: u8 = 0x4f;
/// Data-transfer length used by ChipGenius's extended INQUIRY vendor probe.
pub const EXTENDED_INQUIRY_LEN: usize = 0x80;
/// READ CAPACITY(10) response length.
pub const CAPACITY_LEN: usize = 8;

/// Error produced by BOT/SCSI parsing or execution.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum BotError {
    /// Underlying transport failure.
    Transport(TransportError),
    /// CDB longer than the 16-byte CBWCB field.
    CdbTooLong(usize),
    /// Both data-in and data-out were requested.
    InvalidDataDirection,
    /// Requested transfer length does not fit in CBW's 32-bit field.
    DataLengthTooLarge(usize),
    /// CSW shorter than 13 bytes.
    InvalidCswLength(usize),
    /// CSW signature did not match `USBS`.
    InvalidCswSignature(u32),
    /// CSW tag did not echo the CBW tag.
    TagMismatch { expected: u32, actual: u32 },
    /// Device reported a non-zero CSW status.
    CommandStatus { status: u8, residue: u32 },
    /// A response was shorter than required.
    ShortResponse {
        context: &'static str,
        expected: usize,
        actual: usize,
    },
}

impl fmt::Display for BotError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            BotError::Transport(err) => write!(f, "{err}"),
            BotError::CdbTooLong(len) => {
                write!(f, "SCSI CDB too long: {len} bytes (max 16)")
            }
            BotError::InvalidDataDirection => {
                write!(f, "BOT command requested both data-in and data-out")
            }
            BotError::DataLengthTooLarge(len) => {
                write!(f, "BOT data length {len} does not fit in 32 bits")
            }
            BotError::InvalidCswLength(len) => {
                write!(f, "invalid CSW length {len} (expected 13)")
            }
            BotError::InvalidCswSignature(sig) => {
                write!(f, "invalid CSW signature 0x{sig:08X}")
            }
            BotError::TagMismatch { expected, actual } => {
                write!(f, "CSW tag mismatch: expected {expected}, got {actual}")
            }
            BotError::CommandStatus { status, residue } => {
                write!(
                    f,
                    "BOT command failed with status {status} (residue {residue})"
                )
            }
            BotError::ShortResponse {
                context,
                expected,
                actual,
            } => write!(
                f,
                "short {context} response: expected at least {expected} bytes, got {actual}"
            ),
        }
    }
}

impl std::error::Error for BotError {}

impl From<TransportError> for BotError {
    fn from(value: TransportError) -> Self {
        BotError::Transport(value)
    }
}

/// Build a 31-byte Command Block Wrapper.
pub fn build_cbw(
    tag: u32,
    data_len: u32,
    flags: u8,
    cdb: &[u8],
) -> Result<[u8; CBW_LEN], BotError> {
    if cdb.len() > 16 {
        return Err(BotError::CdbTooLong(cdb.len()));
    }
    let mut cbw = [0u8; CBW_LEN];
    cbw[0..4].copy_from_slice(&CBW_SIGNATURE.to_le_bytes());
    cbw[4..8].copy_from_slice(&tag.to_le_bytes());
    cbw[8..12].copy_from_slice(&data_len.to_le_bytes());
    cbw[12] = flags;
    cbw[13] = 0; // bCBWLUN
    cbw[14] = cdb.len() as u8;
    cbw[15..15 + cdb.len()].copy_from_slice(cdb);
    Ok(cbw)
}

/// Parsed 13-byte Command Status Wrapper.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Csw {
    /// Echoed CBW tag.
    pub tag: u32,
    /// Data residue.
    pub residue: u32,
    /// Status: 0 pass, 1 failed, 2 phase error.
    pub status: u8,
}

/// Parse a CSW response.
pub fn parse_csw(data: &[u8]) -> Result<Csw, BotError> {
    if data.len() < CSW_LEN {
        return Err(BotError::InvalidCswLength(data.len()));
    }
    let signature = u32::from_le_bytes(data[0..4].try_into().expect("4 bytes"));
    if signature != CSW_SIGNATURE {
        return Err(BotError::InvalidCswSignature(signature));
    }
    let tag = u32::from_le_bytes(data[4..8].try_into().expect("4 bytes"));
    let residue = u32::from_le_bytes(data[8..12].try_into().expect("4 bytes"));
    let status = data[12];
    Ok(Csw {
        tag,
        residue,
        status,
    })
}

/// BOT command executor with an incrementing CBW tag.
#[derive(Debug, Clone)]
pub struct Bot {
    next_tag: u32,
}

impl Default for Bot {
    fn default() -> Self {
        Self::new()
    }
}

impl Bot {
    /// Create a BOT executor whose first tag is 1.
    pub fn new() -> Self {
        Self { next_tag: 1 }
    }

    /// Execute one BOT command.
    ///
    /// Sends the CBW, transfers data (if any), and reads/validates the CSW.
    /// Returns the received data for data-IN commands.
    pub async fn command<T: UsbTransport>(
        &mut self,
        transport: &mut T,
        ep_out: u8,
        ep_in: u8,
        cdb: &[u8],
        data_out: Option<&[u8]>,
        data_in_len: usize,
    ) -> Result<Vec<u8>, BotError> {
        if data_out.is_some() && data_in_len != 0 {
            return Err(BotError::InvalidDataDirection);
        }
        let tag = self.next_tag;
        self.next_tag = self.next_tag.wrapping_add(1);

        let (flags, data_len) = if data_in_len > 0 {
            let len = u32::try_from(data_in_len)
                .map_err(|_| BotError::DataLengthTooLarge(data_in_len))?;
            (FLAG_DATA_IN, len)
        } else if let Some(out) = data_out {
            let len =
                u32::try_from(out.len()).map_err(|_| BotError::DataLengthTooLarge(out.len()))?;
            (FLAG_DATA_OUT, len)
        } else {
            (FLAG_DATA_OUT, 0)
        };

        let cbw = build_cbw(tag, data_len, flags, cdb)?;
        transport.bulk_out(ep_out, &cbw).await?;

        let mut data = Vec::new();
        let mut data_stalled = false;
        if data_in_len > 0 {
            match transport.bulk_in(ep_in, data_in_len).await {
                Ok(mut bytes) => {
                    if bytes.len() > data_in_len {
                        bytes.truncate(data_in_len);
                    }
                    data = bytes;
                }
                Err(TransportError::Stall) => {
                    let _ = transport.clear_halt(ep_in).await;
                    data_stalled = true;
                }
                Err(err) => return Err(BotError::Transport(err)),
            }
        } else if let Some(out) = data_out {
            if !out.is_empty() {
                match transport.bulk_out(ep_out, out).await {
                    Ok(()) => {}
                    Err(TransportError::Stall) => {
                        let _ = transport.clear_halt(ep_out).await;
                        data_stalled = true;
                    }
                    Err(err) => return Err(BotError::Transport(err)),
                }
            }
        }

        let csw_bytes = match transport.bulk_in(ep_in, CSW_LEN).await {
            Ok(bytes) => bytes,
            Err(TransportError::Stall) => {
                let _ = transport.clear_halt(ep_in).await;
                transport.bulk_in(ep_in, CSW_LEN).await?
            }
            Err(err) => return Err(BotError::Transport(err)),
        };
        let csw = parse_csw(&csw_bytes)?;
        if csw.tag != tag {
            return Err(BotError::TagMismatch {
                expected: tag,
                actual: csw.tag,
            });
        }
        if csw.status != 0 {
            return Err(BotError::CommandStatus {
                status: csw.status,
                residue: csw.residue,
            });
        }
        if data_stalled {
            return Err(BotError::Transport(TransportError::Stall));
        }
        Ok(data)
    }
}

/// CDB for SCSI TEST UNIT READY (6 bytes).
pub fn test_unit_ready_cdb() -> [u8; 6] {
    [0x00; 6]
}

/// CDB for standard SCSI INQUIRY (6 bytes, 36-byte allocation).
pub fn inquiry_cdb() -> [u8; 6] {
    [0x12, 0, 0, 0, INQUIRY_LEN as u8, 0]
}

/// CDB for the extended INQUIRY used by ChipGenius vendor detection.
pub fn extended_inquiry_cdb() -> [u8; 6] {
    [0x12, 0, 0, 0, EXTENDED_INQUIRY_ALLOCATION, 0]
}

/// CDB for SCSI READ CAPACITY(10) (10 bytes).
pub fn read_capacity_10_cdb() -> [u8; 10] {
    [0x25, 0, 0, 0, 0, 0, 0, 0, 0, 0]
}

/// Parsed SCSI INQUIRY strings.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct InquiryInfo {
    /// Vendor identification (bytes 8..16, trimmed).
    pub vendor: String,
    /// Product identification (bytes 16..32, trimmed).
    pub product: String,
    /// Product revision (bytes 32..36, trimmed).
    pub revision: String,
}

fn trim_inquiry_field(bytes: &[u8]) -> String {
    let text = String::from_utf8_lossy(bytes);
    text.trim_matches(|c| c == ' ' || c == '\0').to_string()
}

/// Parse a 36-byte SCSI INQUIRY response.
pub fn parse_inquiry(data: &[u8]) -> Result<InquiryInfo, BotError> {
    if data.len() < INQUIRY_LEN {
        return Err(BotError::ShortResponse {
            context: "INQUIRY",
            expected: INQUIRY_LEN,
            actual: data.len(),
        });
    }
    Ok(InquiryInfo {
        vendor: trim_inquiry_field(&data[8..16]),
        product: trim_inquiry_field(&data[16..32]),
        revision: trim_inquiry_field(&data[32..36]),
    })
}

/// Parsed SCSI READ CAPACITY(10) data.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct CapacityInfo {
    /// Last logical block address.
    pub last_lba: u32,
    /// Logical block length in bytes.
    pub block_length: u32,
    /// Total capacity in bytes.
    pub capacity_bytes: u64,
}

/// Parse an 8-byte READ CAPACITY(10) response.
pub fn parse_capacity(data: &[u8]) -> Result<CapacityInfo, BotError> {
    if data.len() < CAPACITY_LEN {
        return Err(BotError::ShortResponse {
            context: "READ CAPACITY",
            expected: CAPACITY_LEN,
            actual: data.len(),
        });
    }
    let last_lba = u32::from_be_bytes(data[0..4].try_into().expect("4 bytes"));
    let block_length = u32::from_be_bytes(data[4..8].try_into().expect("4 bytes"));
    let capacity_bytes = (last_lba as u64 + 1) * block_length as u64;
    Ok(CapacityInfo {
        last_lba,
        block_length,
        capacity_bytes,
    })
}

/// Send SCSI TEST UNIT READY.
pub async fn scsi_test_unit_ready<T: UsbTransport>(
    bot: &mut Bot,
    transport: &mut T,
    ep_out: u8,
    ep_in: u8,
) -> Result<(), BotError> {
    bot.command(transport, ep_out, ep_in, &test_unit_ready_cdb(), None, 0)
        .await
        .map(|_| ())
}

/// Send SCSI INQUIRY and parse its strings.
pub async fn scsi_inquiry<T: UsbTransport>(
    bot: &mut Bot,
    transport: &mut T,
    ep_out: u8,
    ep_in: u8,
) -> Result<InquiryInfo, BotError> {
    let data = bot
        .command(transport, ep_out, ep_in, &inquiry_cdb(), None, INQUIRY_LEN)
        .await?;
    parse_inquiry(&data)
}

/// Send the extended SCSI INQUIRY used by ChipGenius vendor detection.
pub async fn scsi_extended_inquiry<T: UsbTransport>(
    bot: &mut Bot,
    transport: &mut T,
    ep_out: u8,
    ep_in: u8,
) -> Result<Vec<u8>, BotError> {
    bot.command(
        transport,
        ep_out,
        ep_in,
        &extended_inquiry_cdb(),
        None,
        EXTENDED_INQUIRY_LEN,
    )
    .await
}

/// Send SCSI READ CAPACITY(10) and parse the result.
pub async fn scsi_read_capacity<T: UsbTransport>(
    bot: &mut Bot,
    transport: &mut T,
    ep_out: u8,
    ep_in: u8,
) -> Result<CapacityInfo, BotError> {
    let data = bot
        .command(
            transport,
            ep_out,
            ep_in,
            &read_capacity_10_cdb(),
            None,
            CAPACITY_LEN,
        )
        .await?;
    parse_capacity(&data)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::transport::{ControlInRequest, TransportError};

    struct ScriptedTransport {
        responses: std::collections::VecDeque<Vec<u8>>,
        writes: Vec<(u8, Vec<u8>)>,
        reads: Vec<(u8, usize)>,
    }

    impl ScriptedTransport {
        fn new(responses: Vec<Vec<u8>>) -> Self {
            Self {
                responses: responses.into(),
                writes: Vec::new(),
                reads: Vec::new(),
            }
        }
    }

    impl UsbTransport for ScriptedTransport {
        async fn control_in(
            &mut self,
            _request: ControlInRequest,
        ) -> Result<Vec<u8>, TransportError> {
            Err(TransportError::Unsupported("control".into()))
        }

        async fn bulk_out(&mut self, endpoint: u8, data: &[u8]) -> Result<(), TransportError> {
            self.writes.push((endpoint, data.to_vec()));
            Ok(())
        }

        async fn bulk_in(&mut self, endpoint: u8, len: usize) -> Result<Vec<u8>, TransportError> {
            self.reads.push((endpoint, len));
            self.responses
                .pop_front()
                .ok_or_else(|| TransportError::Io("no scripted response".into()))
        }
    }

    fn block_on<F: std::future::Future>(future: F) -> F::Output {
        let mut future = std::pin::pin!(future);
        let mut cx = std::task::Context::from_waker(std::task::Waker::noop());
        match future.as_mut().poll(&mut cx) {
            std::task::Poll::Ready(value) => value,
            std::task::Poll::Pending => panic!("test future unexpectedly pending"),
        }
    }

    fn csw(tag: u32, residue: u32, status: u8) -> Vec<u8> {
        let mut out = Vec::with_capacity(CSW_LEN);
        out.extend_from_slice(&CSW_SIGNATURE.to_le_bytes());
        out.extend_from_slice(&tag.to_le_bytes());
        out.extend_from_slice(&residue.to_le_bytes());
        out.push(status);
        out
    }

    #[test]
    fn cbw_inquiry_encoding() {
        let cbw = build_cbw(0x1122_3344, 36, FLAG_DATA_IN, &inquiry_cdb()).unwrap();
        assert_eq!(cbw.len(), 31);
        assert_eq!(&cbw[0..4], &[0x55, 0x53, 0x42, 0x43]);
        assert_eq!(&cbw[4..8], &0x1122_3344u32.to_le_bytes());
        assert_eq!(&cbw[8..12], &36u32.to_le_bytes());
        assert_eq!(cbw[12], 0x80);
        assert_eq!(cbw[13], 0);
        assert_eq!(cbw[14], 6);
        assert_eq!(&cbw[15..21], &[0x12, 0, 0, 0, 36, 0]);
        assert!(cbw[21..].iter().all(|b| *b == 0));
    }

    #[test]
    fn cbw_out_and_cdb_length_limits() {
        let cdb = read_capacity_10_cdb();
        let cbw = build_cbw(7, 8, FLAG_DATA_OUT, &cdb).unwrap();
        assert_eq!(cbw[12], 0x00);
        assert_eq!(cbw[14], 10);
        assert_eq!(&cbw[15..25], &cdb);
        assert!(cbw[25..].iter().all(|b| *b == 0));

        let too_long = [0u8; 17];
        assert_eq!(build_cbw(1, 0, 0, &too_long), Err(BotError::CdbTooLong(17)));
    }

    #[test]
    fn csw_parse_and_validation() {
        let bytes = csw(42, 3, 0);
        let parsed = parse_csw(&bytes).unwrap();
        assert_eq!(
            parsed,
            Csw {
                tag: 42,
                residue: 3,
                status: 0
            }
        );
        assert_eq!(parse_csw(&bytes[..12]), Err(BotError::InvalidCswLength(12)));
        let mut bad_sig = bytes.clone();
        bad_sig[0] ^= 0xFF;
        assert!(matches!(
            parse_csw(&bad_sig),
            Err(BotError::InvalidCswSignature(_))
        ));
    }

    #[test]
    fn parses_captured_inquiry_vector() {
        let response = [
            0x00, 0x80, 0x04, 0x02, 0x1f, 0x00, 0x00, 0x00, 0x47, 0x65, 0x6e, 0x65, 0x72, 0x69,
            0x63, 0x20, 0x46, 0x6c, 0x61, 0x73, 0x68, 0x20, 0x44, 0x69, 0x73, 0x6b, 0x20, 0x20,
            0x20, 0x20, 0x20, 0x20, 0x38, 0x2e, 0x30, 0x37,
        ];
        let info = parse_inquiry(&response).unwrap();
        assert_eq!(info.vendor, "Generic");
        assert_eq!(info.product, "Flash Disk");
        assert_eq!(info.revision, "8.07");
        assert!(matches!(
            parse_inquiry(&response[..35]),
            Err(BotError::ShortResponse { .. })
        ));
    }

    #[test]
    fn parses_captured_capacity_vector() {
        let response = [0x00, 0x78, 0x07, 0xff, 0x00, 0x00, 0x02, 0x00];
        let cap = parse_capacity(&response).unwrap();
        assert_eq!(cap.last_lba, 0x0078_07FF);
        assert_eq!(cap.block_length, 512);
        assert_eq!(cap.capacity_bytes, 4_027_580_416);
        assert!(matches!(
            parse_capacity(&response[..7]),
            Err(BotError::ShortResponse { .. })
        ));
    }

    #[test]
    fn bot_command_roundtrips_data_and_tag() {
        let inquiry = vec![
            0x00, 0x80, 0x04, 0x02, 0x1f, 0x00, 0x00, 0x00, 0x47, 0x65, 0x6e, 0x65, 0x72, 0x69,
            0x63, 0x20, 0x46, 0x6c, 0x61, 0x73, 0x68, 0x20, 0x44, 0x69, 0x73, 0x6b, 0x20, 0x20,
            0x20, 0x20, 0x20, 0x20, 0x38, 0x2e, 0x30, 0x37,
        ];
        let mut transport = ScriptedTransport::new(vec![inquiry.clone(), csw(1, 0, 0)]);
        let mut bot = Bot::new();
        let result = block_on(bot.command(
            &mut transport,
            0x01,
            0x82,
            &inquiry_cdb(),
            None,
            INQUIRY_LEN,
        ))
        .unwrap();
        assert_eq!(result, inquiry);
        assert_eq!(transport.writes.len(), 1);
        assert_eq!(transport.writes[0].0, 0x01);
        assert_eq!(transport.writes[0].1.len(), 31);
        assert_eq!(transport.reads, vec![(0x82, 36), (0x82, 13)]);
    }

    #[test]
    fn bot_command_propagates_status_and_tag_errors() {
        let mut transport = ScriptedTransport::new(vec![csw(1, 0, 1)]);
        let mut bot = Bot::new();
        let err = block_on(bot.command(&mut transport, 1, 0x82, &test_unit_ready_cdb(), None, 0))
            .unwrap_err();
        assert_eq!(
            err,
            BotError::CommandStatus {
                status: 1,
                residue: 0
            }
        );

        let mut transport = ScriptedTransport::new(vec![csw(999, 0, 0)]);
        let mut bot = Bot::new();
        let err = block_on(bot.command(&mut transport, 1, 0x82, &test_unit_ready_cdb(), None, 0))
            .unwrap_err();
        assert_eq!(
            err,
            BotError::TagMismatch {
                expected: 1,
                actual: 999
            }
        );
    }

    #[test]
    fn bot_command_clears_halt_and_drains_csw_on_bulk_in_stall() {
        struct StallTransport {
            events: std::collections::VecDeque<Result<Vec<u8>, TransportError>>,
            cleared: Vec<u8>,
        }

        impl UsbTransport for StallTransport {
            async fn control_in(
                &mut self,
                _request: ControlInRequest,
            ) -> Result<Vec<u8>, TransportError> {
                Err(TransportError::Unsupported("control".into()))
            }

            async fn bulk_out(&mut self, _endpoint: u8, _data: &[u8]) -> Result<(), TransportError> {
                Ok(())
            }

            async fn bulk_in(&mut self, _endpoint: u8, _len: usize) -> Result<Vec<u8>, TransportError> {
                self.events
                    .pop_front()
                    .unwrap_or_else(|| Err(TransportError::Io("empty".into())))
            }

            async fn clear_halt(&mut self, endpoint: u8) -> Result<(), TransportError> {
                self.cleared.push(endpoint);
                Ok(())
            }
        }

        let mut transport = StallTransport {
            events: std::collections::VecDeque::from([
                Err(TransportError::Stall),
                Ok(csw(1, 8, 1)),
                Ok(vec![0xAA; 8]),
                Ok(csw(2, 0, 0)),
            ]),
            cleared: Vec::new(),
        };
        let mut bot = Bot::new();
        let err = block_on(bot.command(
            &mut transport,
            0x01,
            0x81,
            &read_capacity_10_cdb(),
            None,
            CAPACITY_LEN,
        ))
        .unwrap_err();
        assert_eq!(
            err,
            BotError::CommandStatus {
                status: 1,
                residue: 8
            }
        );
        assert_eq!(transport.cleared, vec![0x81]);

        let ok = block_on(bot.command(
            &mut transport,
            0x01,
            0x81,
            &read_capacity_10_cdb(),
            None,
            CAPACITY_LEN,
        ))
        .unwrap();
        assert_eq!(ok, vec![0xAA; 8]);
    }
}
