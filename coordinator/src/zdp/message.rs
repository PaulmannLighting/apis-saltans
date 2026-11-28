use bytes::Bytes;
use tokio::sync::oneshot::Sender;
use zb_aps::apsde::DataRequest;
use zb_core::short_id::Device;
use zb_hw::ZdpOperationScope;
use zb_zdp::{Command, Frame};

use crate::aps::TransmissionResponse;
use crate::correlation::{CancellationMessage, Token};
use crate::response::ApsProtocolResponse;
use crate::zdp::ZdpKey;
use crate::{Error, ReceivedIndication};

/// Messages exchanged with the transceiver actor.
#[derive(Debug)]
pub enum Message {
    /// A hardware-level event.
    Received {
        /// APSDE indication containing the parsed ZDP frame.
        indication: ReceivedIndication<Frame<Command>>,

        /// Whether the hardware backend requires the coordinator to send a ZDO response.
        response_required: bool,

        /// Network lifetime captured when this indication arrived.
        scope: Option<ZdpOperationScope>,
    },

    /// An address reply whose optional payload is decoded after correlation.
    ReceivedAddressReply {
        /// APSDE indication containing the original ZDP frame bytes.
        indication: ReceivedIndication<Bytes>,
    },

    /// Fail pending protocol responses because the Zigbee network went down.
    NetworkDown,

    /// Fail pending protocol responses and stop because hardware events are unavailable.
    HardwareUnavailable,

    /// Cancel a pending protocol response whose future was dropped.
    Cancel {
        /// Coordinator-private identity of the protocol transaction to cancel.
        token: Token<ZdpKey>,
    },

    /// Expire a pending protocol response.
    ResponseTimeout {
        /// Coordinator-private identity whose response timeout elapsed.
        token: Token<ZdpKey>,
    },

    /// Release a response identity after its late-response grace period.
    QuarantineTimeout {
        /// Coordinator-private identity whose quarantine timeout elapsed.
        token: Token<ZdpKey>,
    },

    /// Report a failed deferred APS completion for a locally generated ZDP response.
    ReplyTransmissionFailed {
        /// Hardware failure reported after the response was queued.
        error: zb_hw::Error,
    },

    /// Retire a completed background ZDP server operation.
    ServerOperationFinished {
        /// Coordinator-private identity of the completed operation.
        id: u64,
    },

    /// Complete background handoff of a communicating request to the APS actor.
    CommunicationSubmissionFinished {
        /// Coordinator-private identity of the completed submission.
        id: u64,
        /// APS actor handoff result.
        result: Result<TransmissionResponse, Error>,
    },

    /// Communicate a unicast with an expected response.
    Communicate {
        /// Remote device expected to answer the request.
        device: Device,
        /// Complete APS data-service request.
        request: DataRequest<Bytes>,
        /// The response channel.
        response: Sender<Result<ApsProtocolResponse<Command>, Error>>,
    },
}

impl CancellationMessage for Message {
    type Key = ZdpKey;

    fn from_cancellation(token: Token<ZdpKey>) -> Self {
        Self::Cancel { token }
    }
}
