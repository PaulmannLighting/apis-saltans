use std::time::Duration;

use bytes::Bytes;
use tokio::sync::oneshot::Sender;
use zb_aps::apsde::{DataRequest, NetworkAddress};
use zb_core::IeeeAddress;
use zb_core::short_id::Device;
use zb_zdp::SimpleDescriptor;

pub use self::channel::Channel;
pub use self::channel_mask::ChannelMask;
pub use self::found_network::{FoundNetwork, NetworkDescriptor};
pub use self::scan_duration::ScanDuration;
pub use self::scanned_channel::ScannedChannel;
#[cfg(feature = "coordinator")]
use crate::ApsReservation;
use crate::common::Error;
use crate::{
    AddressDiscovery, AddressDiscoveryRequest, BackupCapabilities, NetworkBackup,
    NetworkUpdateOutcome, NetworkUpdateRequest, RestoreOptions, RestoreReport, ZdpOperationScope,
};

mod channel;
mod channel_mask;
mod found_network;
mod scan_duration;
mod scanned_channel;

/// Messages exchanged with the NCP driver actor.
#[cfg_attr(
    not(all(feature = "coordinator", feature = "driver")),
    allow(dead_code)
)]
pub enum Message {
    /// Discover registered optional operations.
    GetBackupCapabilities {
        /// One-shot capability result.
        response: Sender<Result<BackupCapabilities, Error>>,
    },

    /// Capture a complete core network snapshot.
    DumpNetwork {
        /// One-shot backup result.
        response: Sender<Result<NetworkBackup, Error>>,
    },

    /// Restore core network state while keeping the target network stopped.
    RestoreNetwork {
        /// Boxed complete request keeps mailbox variants small.
        request: Box<RestoreRequest>,
        /// One-shot persistence and verification result.
        response: Sender<Result<RestoreReport, Error>>,
    },

    /// Return the NCP's local application endpoint descriptors.
    GetEndpoints {
        /// One-shot channel used to return local simple descriptors or a driver error.
        response: Sender<Result<Box<[SimpleDescriptor]>, Error>>,
    },

    /// Read the local neighbor table and APS payload budget for an address response.
    AddressDiscovery {
        /// Destination of the ZDP address response.
        destination: NetworkAddress,
        /// One-shot lookup result.
        response: Sender<Result<AddressDiscovery, Error>>,
    },

    /// Hand an address request back to firmware for native processing.
    HandleAddressDiscovery {
        /// The delegated request and its routing information.
        request: AddressDiscoveryRequest,
        /// Network lifetime of the delegated operation, when scoped.
        scope: Option<ZdpOperationScope>,
        /// One-shot handoff result.
        response: Sender<Result<(), Error>>,
    },

    /// Perform a ZDP Network Update delegated by the NCP.
    NetworkUpdate {
        /// The incoming update and its source information.
        request: NetworkUpdateRequest,
        /// Network lifetime of the delegated operation, when scoped.
        scope: Option<ZdpOperationScope>,
        /// One-shot operation result.
        response: Sender<Result<NetworkUpdateOutcome, Error>>,
    },

    /// Return the PAN ID.
    GetPanId {
        /// One-shot channel used to return the PAN ID or driver error.
        response: Sender<Result<u16, Error>>,
    },

    /// Return the IEEE address of the coordinator.
    GetIeeeAddress {
        /// One-shot channel used to return the IEEE address or driver error.
        response: Sender<Result<IeeeAddress, Error>>,
    },

    /// Scan for networks.
    ScanNetworks {
        /// Bit mask selecting the Zigbee channels to scan.
        channel_mask: ChannelMask,
        /// Scan duration exponent.
        duration: ScanDuration,
        /// One-shot channel used to return discovered networks or driver error.
        response: Sender<Result<Vec<FoundNetwork>, Error>>,
    },

    /// Scan Zigbee channels.
    ScanChannels {
        /// Bit mask selecting the Zigbee channels to scan.
        channel_mask: ChannelMask,
        /// Scan duration exponent.
        duration: ScanDuration,
        /// One-shot channel used to return channel scan results or driver error.
        response: Sender<Result<Vec<ScannedChannel>, Error>>,
    },

    /// Allow devices to join the network.
    AllowJoins {
        /// Requested permit-join duration.
        duration: Duration,
        /// One-shot channel used to return the actual permit-join duration or driver error.
        response: Sender<Result<Duration, Error>>,
    },

    /// Send a route request.
    RouteRequest {
        /// Maximum route discovery radius.
        radius: u8,
        /// One-shot channel used to return success or driver error.
        response: Sender<Result<(), Error>>,
    },

    /// Return the IEEE address corresponding to a short ID.
    TranslateIeeeAddress {
        /// NWK short ID to resolve.
        short_id: Device,
        /// One-shot channel used to return the IEEE address or driver error.
        response: Sender<Result<IeeeAddress, Error>>,
    },

    /// Return the short ID corresponding to an IEEE address.
    TranslateShortId {
        /// IEEE address to resolve.
        ieee_address: IeeeAddress,
        /// One-shot channel used to return the short ID or driver error.
        response: Sender<Result<Device, Error>>,
    },

    /// Submit an APS data-service request.
    Transmit {
        /// APS data-service request to transmit.
        request: DataRequest<Bytes>,
        /// APS frame counter assigned by the coordinator APS actor.
        counter: u8,
        /// One-shot channel used to report whether the backend accepted the request.
        response: Sender<Result<(), Error>>,
    },

    /// Submit a reply to a delegated ZDP request on the network that received it.
    TransmitZdpReply {
        /// The request is boxed to keep scoped replies within the existing mailbox slot size.
        request: Box<DataRequest<Bytes>>,
        /// APS frame counter assigned by the coordinator APS actor.
        counter: u8,
        /// Network lifetime of the incoming ZDP request.
        scope: ZdpOperationScope,
        /// One-shot channel used to report whether the backend accepted the request.
        response: Sender<Result<(), Error>>,
    },

    /// Submit a frame under a managed coordinator APS reservation.
    #[cfg(feature = "coordinator")]
    TransmitReserved {
        /// Boxed payload preserving the NCP mailbox slot size.
        request: Box<ReservedApsRequest>,
        /// One-shot backend-acceptance result.
        response: Sender<Result<(), Error>>,
    },
}

/// Data needed to submit a frame under a managed coordinator APS session.
#[cfg(feature = "coordinator")]
#[cfg_attr(not(feature = "driver"), allow(dead_code))]
pub struct ReservedApsRequest {
    /// Frame to transmit.
    pub request: DataRequest<Bytes>,
    /// NCP counter ownership across coordinator instances.
    pub reservation: ApsReservation,
    /// Network lifetime for a delegated ZDP reply.
    pub scope: Option<ZdpOperationScope>,
}

/// Owned restore payload, allocated only when restoration is requested.
#[cfg_attr(not(feature = "driver"), allow(dead_code))]
pub struct RestoreRequest {
    /// Original snapshot; actor dispatch prepares outgoing counters.
    pub backup: NetworkBackup,
    /// Explicit counter advancement policy.
    pub options: RestoreOptions,
}
