#![forbid(unsafe_code)]
//! The small OS/USB boundary implemented by the CLI (nusb) or a future WebUSB
//! backend.

use std::fmt;

/// Control transfer type field (`bmRequestType` bits 5..6).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ControlType {
    /// USB standard request.
    Standard,
    /// USB class request.
    Class,
    /// Vendor-specific request.
    Vendor,
}

/// Control transfer recipient field (`bmRequestType` bits 0..4).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Recipient {
    /// Device as a whole.
    Device,
    /// A specific interface.
    Interface,
    /// A specific endpoint.
    Endpoint,
    /// Some other recipient.
    Other,
}

/// Parameters for a control IN transfer.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ControlInRequest {
    /// Request type.
    pub control_type: ControlType,
    /// Recipient.
    pub recipient: Recipient,
    /// `bRequest`.
    pub request: u8,
    /// `wValue`.
    pub value: u16,
    /// `wIndex`.
    pub index: u16,
    /// Number of bytes to read.
    pub length: u16,
}

/// Error produced by an underlying USB transport.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TransportError {
    /// The device disappeared.
    Disconnected,
    /// The endpoint reported a STALL (halt) condition.
    Stall,
    /// An OS/transport I/O error occurred.
    Io(String),
    /// The operation is not supported by the backend.
    Unsupported(String),
    /// The backend rejected malformed protocol input.
    Protocol(String),
}

impl fmt::Display for TransportError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            TransportError::Disconnected => write!(f, "device disconnected"),
            TransportError::Stall => write!(f, "endpoint stalled"),
            TransportError::Io(msg) => write!(f, "transport I/O error: {msg}"),
            TransportError::Unsupported(msg) => write!(f, "unsupported transport operation: {msg}"),
            TransportError::Protocol(msg) => write!(f, "transport protocol error: {msg}"),
        }
    }
}

impl std::error::Error for TransportError {}

/// Minimal asynchronous USB transport interface.
///
/// The CLI implements this trait with `nusb`; a WebUSB implementation can map
/// the same methods to JS promises.
#[allow(async_fn_in_trait)]
pub trait UsbTransport {
    /// Perform a control IN transfer.
    async fn control_in(&mut self, request: ControlInRequest) -> Result<Vec<u8>, TransportError>;
    /// Write bytes to a bulk OUT endpoint (address includes direction bit 0).
    async fn bulk_out(&mut self, endpoint: u8, data: &[u8]) -> Result<(), TransportError>;
    /// Read up to `len` bytes from a bulk IN endpoint (address includes bit 7).
    ///
    /// Implementations may round the requested transfer length up to the
    /// endpoint packet size but must return only the bytes actually
    /// transferred.
    async fn bulk_in(&mut self, endpoint: u8, len: usize) -> Result<Vec<u8>, TransportError>;
    /// Clear a halted (STALL) condition on the given bulk endpoint.
    async fn clear_halt(&mut self, _endpoint: u8) -> Result<(), TransportError> {
        Ok(())
    }
}
