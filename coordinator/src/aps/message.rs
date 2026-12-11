use std::sync::Arc;

use bytes::Bytes;
use tokio::sync::oneshot::Sender;
use zb_aps::apsde::{ConfirmStatus, DataRequest};
use zb_hw::{ApsAdmission, ZdpOperationScope};

use super::{TransmissionResponse, TransmissionToken};
use crate::Error;

/// Messages exchanged with the APS actor.
#[derive(Debug)]
pub enum Message {
    /// Transmit an APS data frame.
    Transmit {
        /// APS data-service request to submit.
        request: DataRequest<Bytes>,
        /// Optional live authorization evaluated at driver admission.
        admission: Option<Arc<dyn ApsAdmission>>,
        /// Network lifetime of a reply to a delegated ZDP request.
        scope: Option<ZdpOperationScope>,
        /// Channel used to return the deferred APS completion.
        response: Sender<Result<TransmissionResponse, Error>>,
    },

    /// Complete a background submission to the hardware backend.
    SubmissionFinished {
        /// Coordinator-private identity of the submitted transmission.
        token: TransmissionToken,
        /// Backend acceptance or rejection.
        result: Result<(), zb_hw::Error>,
    },

    /// Data confirmation reported by the hardware event stream.
    Confirm {
        /// APS counter of the confirmed transmission.
        counter: u8,
        /// Allocation generation captured at hardware-event ingress.
        generation: Option<u64>,
        /// APSDE or propagated NWK completion status.
        status: ConfirmStatus,
    },

    /// Cancel a pending confirmation whose future was dropped.
    Cancel {
        /// Coordinator-private identity of the pending confirmation to cancel.
        token: TransmissionToken,
    },

    /// Check an accepted transmission at its hardware-confirmation deadline.
    ConfirmationTimeout {
        /// Coordinator-private identity that makes the actor terminal if still unconfirmed.
        token: TransmissionToken,
    },

    /// Fail every pending acknowledged transmission because the network went down.
    NetworkDown,

    /// Fail every pending transmission and stop because hardware events are unavailable.
    HardwareUnavailable,
}
