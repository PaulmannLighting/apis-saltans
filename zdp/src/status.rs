use core::fmt::{Formatter, LowerHex, UpperHex};

use num_enum::{IntoPrimitive, TryFromPrimitive};
use thiserror::Error;

pub use self::displayable::Displayable;

mod displayable;

/// Status codes returned by various ZDP services.
#[derive(Clone, Copy, Debug, Eq, Error, Hash, IntoPrimitive, PartialEq, TryFromPrimitive)]
#[num_enum(error_type(name = u8, constructor = core::convert::identity))]
#[repr(u8)]
pub enum Status {
    /// Operation was successful.
    #[error("SUCCESS")]
    Success = 0x00,

    /// Invalid request type.
    #[error("INV_REQUESTTYPE")]
    InvalidRequestType = 0x80,

    /// Device not found.
    #[error("DEVICE_NOT_FOUND")]
    DeviceNotFound = 0x81,

    /// Invalid endpoint.
    #[error("INVALID_EP")]
    InvalidEndpoint = 0x82,

    /// Device is not active.
    #[error("NOT_ACTIVE")]
    NotActive = 0x83,

    /// Operation not supported.
    #[error("NOT_SUPPORTED")]
    NotSupported = 0x84,

    /// Operation timed out.
    #[error("TIMEOUT")]
    Timeout = 0x85,

    /// No match found.
    #[error("NO_MATCH")]
    NoMatch = 0x86,

    /// No entry found.
    #[error("NO_ENTRY")]
    NoEntry = 0x88,

    /// No descriptor found.
    #[error("NO_DESCRIPTOR")]
    NoDescriptor = 0x89,

    /// Insufficient space.
    #[error("INSUFFICIENT_SPACE")]
    InsufficientSpace = 0x8A,

    /// Operation not permitted.
    #[error("NOT_PERMITTED")]
    NotPermitted = 0x8B,

    /// Table is full.
    #[error("TABLE_FULL")]
    TableFull = 0x8C,

    /// Not authorized.
    #[error("NOT_AUTHORIZED")]
    NotAuthorized = 0x8D,

    /// Device binding table is full.
    #[error("DEVICE_BINDING_TABLE_FULL")]
    DeviceBindingTableFull = 0x8E,

    /// Invalid index.
    #[error("INVALID_INDEX")]
    InvalidIndex = 0x8F,

    /// Frame too large.
    #[error("FRAME_TOO_LARGE")]
    FrameTooLarge = 0x90,

    /// Bad key negotiation method.
    #[error("BAD_KEY_NEGOTIATION_METHOD")]
    BadKeyNegotiationMethod = 0x91,

    /// Temporary failure.
    #[error("TEMPORARY_FAILURE")]
    TemporaryFailure = 0x92,

    /// A required TLV was absent. This value is shared with the network layer.
    #[error("MISSING_TLV")]
    MissingTlv = 0xD6,

    /// A TLV was malformed. This value is shared with the network layer.
    #[error("INVALID_TLV")]
    InvalidTlv = 0xD7,
}

impl Status {
    /// Returns a string representation of the status code.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Success => "SUCCESS",
            Self::InvalidRequestType => "INV_REQUESTTYPE",
            Self::DeviceNotFound => "DEVICE_NOT_FOUND",
            Self::InvalidEndpoint => "INVALID_EP",
            Self::NotActive => "NOT_ACTIVE",
            Self::NotSupported => "NOT_SUPPORTED",
            Self::Timeout => "TIMEOUT",
            Self::NoMatch => "NO_MATCH",
            Self::NoEntry => "NO_ENTRY",
            Self::NoDescriptor => "NO_DESCRIPTOR",
            Self::InsufficientSpace => "INSUFFICIENT_SPACE",
            Self::NotPermitted => "NOT_PERMITTED",
            Self::TableFull => "TABLE_FULL",
            Self::NotAuthorized => "NOT_AUTHORIZED",
            Self::DeviceBindingTableFull => "DEVICE_BINDING_TABLE_FULL",
            Self::InvalidIndex => "INVALID_INDEX",
            Self::FrameTooLarge => "FRAME_TOO_LARGE",
            Self::BadKeyNegotiationMethod => "BAD_KEY_NEGOTIATION_METHOD",
            Self::TemporaryFailure => "TEMPORARY_FAILURE",
            Self::MissingTlv => "MISSING_TLV",
            Self::InvalidTlv => "INVALID_TLV",
        }
    }
}

impl UpperHex for Status {
    fn fmt(&self, f: &mut Formatter<'_>) -> core::fmt::Result {
        UpperHex::fmt(&(*self as u8), f)
    }
}

impl LowerHex for Status {
    fn fmt(&self, f: &mut Formatter<'_>) -> core::fmt::Result {
        LowerHex::fmt(&(*self as u8), f)
    }
}

#[cfg(test)]
mod tests {
    use le_stream::{FromLeStream, ToLeStream};

    use super::Status;
    use crate::MgmtNwkBeaconSurveyRsp;

    #[test]
    fn zdp_tlv_errors_round_trip_as_typed_status_codes() {
        for (wire, status, name) in [
            (0xd6, Status::MissingTlv, "MISSING_TLV"),
            (0xd7, Status::InvalidTlv, "INVALID_TLV"),
        ] {
            assert_eq!(Status::try_from(wire), Ok(status));
            assert_eq!(status.as_str(), name);
            let response = MgmtNwkBeaconSurveyRsp::new(Err(status)).expect("error response");
            assert!(response.to_le_stream().eq([wire]));
            let decoded = MgmtNwkBeaconSurveyRsp::from_le_stream([wire].into_iter()).unwrap();
            assert_eq!(decoded.status(), Ok(status));
        }
    }
}
