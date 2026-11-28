//! Coordinator-API errors.

use std::fmt::{self, Display};
use std::time::Duration;

use thiserror::Error as ThisError;
use tokio::sync::mpsc::error::SendError;
use tokio::sync::oneshot::error::RecvError;
use tokio::time::error::Elapsed;
use zb_aps::apsde::RequestDestination;
use zb_core::IeeeAddress;

pub use self::optional::Optional;
pub use self::status_ext::StatusExt;
use crate::ota::UpdateError;

mod optional;
mod status_ext;

/// Errors that can occur in the coordinator-API.
#[derive(Debug, ThisError)]
pub enum Error {
    /// Hardware error.
    #[error("Hardware error: {0}")]
    Hardware(#[from] zb_hw::Error),

    /// A requested startup restore failed or was cancelled before successful completion.
    #[error("A requested network restore has not completed successfully")]
    RestoreIncomplete,

    /// Transmission through the channel failed.
    #[error("Sending failed")]
    SendError,

    /// Receiving of response failed.
    #[error("Receiving failed: {0}")]
    ReceiveError(#[from] RecvError),

    /// Invalid response type.
    #[error("Invalid response type: {0}")]
    InvalidResponseType(String),

    /// The device reported success without the command-specific response required by the request.
    #[error("Unexpected successful Default Response for command {command_id:#04X}")]
    UnexpectedDefaultResponse {
        /// The outgoing command identified by the Default Response.
        command_id: u8,
    },

    /// Unknown device.
    #[error("Unknown device: {0}")]
    UnknownDevice(IeeeAddress),

    /// Invalid application endpoint.
    #[error("Invalid application endpoint: {0:#04X}")]
    InvalidApplicationEndpoint(u8),

    /// A request expecting a ZCL response does not target one individual network endpoint.
    #[error("Invalid ZCL communication destination: {0:?}")]
    InvalidZclCommunicationDestination(RequestDestination),

    /// A Configure Reporting request contained no attributes.
    #[error(transparent)]
    EmptyReportingConfiguration(#[from] zb_zcl::global::configure_reporting::EmptyConfiguration),

    /// A supplied group name cannot be encoded as a ZCL group name.
    #[error("Invalid group name: {0}")]
    InvalidGroupName(#[from] zb_zcl::groups::InvalidGroupName),

    /// A scene recall used a destination incompatible with its scene group.
    #[error("Invalid scene recall destination: {0:?}")]
    InvalidSceneRecallDestination(RequestDestination),

    /// A response-free ZCL unicast left default responses enabled.
    #[error("ZCL transmit requires default responses to be disabled for individual unicasts")]
    ZclDefaultResponseEnabled,

    /// Invalid rate.
    #[error("Invalid dimming rate: {0:?}")]
    DurationOutOfBounds(Duration),

    /// ZCL status error, preserving unknown raw status bytes.
    #[error("ZCL error: {}", display_status(.0))]
    Zcl(Result<zb_zcl::Status, u8>),

    /// ZDP status error, preserving unknown raw status bytes.
    #[error("ZDP error: {}", display_status(.0))]
    Zdp(Result<zb_zdp::Status, u8>),

    /// A request exceeded its allotted response time.
    #[error("Timeout: {0:?}")]
    Timeout(#[from] Elapsed),

    /// Every protocol transaction sequence in the requested correlation domain is unavailable.
    #[error("No protocol transaction sequence is available")]
    TransactionSequenceExhausted,

    /// Every APS counter is pending or quarantined.
    #[error("No APS counter is available")]
    ApsCounterExhausted,

    /// A correlated ZCL or ZDP response did not arrive before its deadline.
    #[error("Protocol response timed out")]
    ProtocolResponseTimeout,

    /// A coordinator-managed OTA update failed.
    #[error("OTA update failed: {0}")]
    Ota(#[from] UpdateError),
}

impl<T> From<SendError<T>> for Error {
    fn from(_: SendError<T>) -> Self {
        Self::SendError
    }
}

impl From<Result<zb_zcl::Status, u8>> for Error {
    fn from(status: Result<zb_zcl::Status, u8>) -> Self {
        Self::Zcl(status)
    }
}

impl From<Result<zb_zdp::Status, u8>> for Error {
    fn from(error: Result<zb_zdp::Status, u8>) -> Self {
        Self::Zdp(error)
    }
}

fn display_status<T>(status: &Result<T, u8>) -> impl Display + '_
where
    T: Display,
{
    fmt::from_fn(|f| match status {
        Ok(status) => status.fmt(f),
        Err(raw) => write!(f, "{raw:#04x}"),
    })
}

impl Error {
    /// Inspect a portable Zigbee networking failure reported by the hardware.
    ///
    /// Response timeouts and unclassified backend errors return `None`.
    #[must_use]
    pub const fn network_error(&self) -> Option<zb_hw::NetworkError> {
        match self {
            Self::Hardware(error) => error.network_error(),
            _ => None,
        }
    }
}
