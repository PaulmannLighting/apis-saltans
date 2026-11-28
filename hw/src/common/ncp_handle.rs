#[cfg(feature = "driver")]
use std::num::NonZeroUsize;
#[cfg(feature = "coordinator")]
use std::time::Duration;

#[cfg(feature = "coordinator")]
use bytes::Bytes;
#[cfg(feature = "driver")]
use tokio::sync::mpsc::Receiver;
use tokio::sync::mpsc::{Sender, WeakSender};
#[cfg(feature = "coordinator")]
use tokio::sync::oneshot::channel;
#[cfg(feature = "coordinator")]
use zb_aps::apsde::{DataRequest, NetworkAddress};
#[cfg(feature = "coordinator")]
use zb_core::IeeeAddress;
#[cfg(feature = "coordinator")]
use zb_core::short_id::Device;
#[cfg(feature = "coordinator")]
use zb_zdp::SimpleDescriptor;

use super::message::Message;
#[cfg(feature = "coordinator")]
use super::message::RestoreRequest;
#[cfg(feature = "coordinator")]
use super::message::{ChannelMask, FoundNetwork, ScanDuration, ScannedChannel};
#[cfg(feature = "coordinator")]
use super::{aps_session::ApsSessions, message::ReservedApsRequest};
#[cfg(feature = "coordinator")]
use crate::{
    AddressDiscovery, AddressDiscoveryRequest, BackupCapabilities, Error, NetworkBackup,
    NetworkUpdateOutcome, NetworkUpdateRequest, RestoreOptions, RestoreReport,
};
use crate::{
    AddressDiscoveryMode, BasicNetworkUpdateMode, NetworkUpdateCapabilities, ZdpOperationScope,
};
#[cfg(feature = "coordinator")]
use crate::{ApsReservation, ApsSessionGuard};

/// A handle on the NCP driver actor.
#[derive(Clone, Debug)]
pub struct NcpHandle {
    sender: Sender<Message>,
    #[cfg(feature = "coordinator")]
    aps_sessions: ApsSessions,
    address_discovery_mode: AddressDiscoveryMode,
    network_update_capabilities: NetworkUpdateCapabilities,
    zdp_operation_scope: Option<ZdpOperationScope>,
}

impl NcpHandle {
    #[cfg(feature = "driver")]
    pub(crate) fn channel(
        capacity: NonZeroUsize,
        address_discovery_mode: AddressDiscoveryMode,
        network_update_capabilities: NetworkUpdateCapabilities,
    ) -> (Self, Receiver<Message>) {
        let (sender, receiver) = tokio::sync::mpsc::channel(capacity.get());
        let handle = Self {
            sender,
            #[cfg(feature = "coordinator")]
            aps_sessions: ApsSessions::default(),
            address_discovery_mode,
            network_update_capabilities,
            zdp_operation_scope: None,
        };
        (handle, receiver)
    }

    #[cfg(feature = "coordinator")]
    async fn send(&self, message: Message) -> Result<(), Error> {
        Ok(self.sender.send(message).await?)
    }

    /// Create a weak handle that does not keep the driver actor channel open.
    #[must_use]
    pub fn downgrade(&self) -> WeakNcpHandle {
        WeakNcpHandle {
            sender: self.sender.downgrade(),
            #[cfg(feature = "coordinator")]
            aps_sessions: self.aps_sessions.clone(),
            address_discovery_mode: self.address_discovery_mode,
            network_update_capabilities: self.network_update_capabilities,
            zdp_operation_scope: self.zdp_operation_scope.clone(),
        }
    }

    /// Return whether the driver actor channel has closed.
    #[must_use]
    pub fn is_closed(&self) -> bool {
        self.sender.is_closed()
    }

    /// Discover dump and restore operations registered at actor construction.
    /// Extension compatibility is validated against the target during restoration.
    ///
    /// # Errors
    /// Returns `Error::ActorUnavailable` if the actor has stopped.
    #[cfg(feature = "coordinator")]
    pub async fn backup_capabilities(&self) -> Result<BackupCapabilities, Error> {
        let (response, receiver) = channel();
        self.send(Message::GetBackupCapabilities { response })
            .await?;
        receiver.await?
    }

    /// Capture core Zigbee network state, including security secrets and its coverage.
    /// Application-level state is excluded. Protect the returned backup at rest and in transit.
    ///
    /// # Errors
    /// Returns unsupported, actor-unavailable, or backend snapshot errors.
    #[cfg(feature = "coordinator")]
    pub async fn dump_network(&self) -> Result<NetworkBackup, Error> {
        let (response, receiver) = channel();
        self.send(Message::DumpNetwork { response }).await?;
        receiver.await?
    }

    /// Restore core network state on an offline target.
    ///
    /// Dispatch advances outgoing counters before target validation and writes. The backend must
    /// verify the restored state before reporting success. Complete restores require backend
    /// startup afterward. An opted-in rejoin restore can form a running network and reports the
    /// resulting state. Stop coordinator protocol actors before restoring. Dropping this future
    /// after enqueueing leaves the hardware restore in progress; verify its outcome before use.
    ///
    /// # Errors
    /// Returns unsupported, validation, target compatibility, counter, or hardware restore errors.
    /// Hardware failures identify whether persistent state may have changed.
    #[cfg(feature = "coordinator")]
    pub async fn restore_network(
        &self,
        backup: NetworkBackup,
        options: RestoreOptions,
    ) -> Result<RestoreReport, Error> {
        let (response, receiver) = channel();
        let request = Box::new(RestoreRequest { backup, options });
        self.send(Message::RestoreNetwork { request, response })
            .await?;
        receiver.await?
    }

    /// Return the local application endpoints provided by the NCP.
    ///
    /// The returned descriptors contain the endpoint ID, profile, device ID, application version,
    /// and input and output cluster lists advertised by each local endpoint. Coordinator-level ZDP
    /// and binding operations use these descriptors as the authoritative local endpoint set.
    ///
    /// # Errors
    ///
    /// Returns an error if the driver actor is unavailable or the NCP cannot provide its local
    /// endpoint descriptors.
    #[cfg(feature = "coordinator")]
    pub async fn get_endpoints(&self) -> Result<Box<[SimpleDescriptor]>, Error> {
        let (response, receiver) = channel();
        self.send(Message::GetEndpoints { response }).await?;
        receiver.await?
    }

    /// Get the PAN ID of the coordinator's current network.
    ///
    /// # Errors
    ///
    /// Returns an error if the operation fails.
    #[cfg(feature = "coordinator")]
    pub async fn get_pan_id(&self) -> Result<u16, Error> {
        let (response, receiver) = channel();
        self.send(Message::GetPanId { response }).await?;
        receiver.await?
    }

    /// Get the IEEE address of the network manager.
    ///
    /// # Errors
    ///
    /// Returns an error if the operation fails.
    #[cfg(feature = "coordinator")]
    pub async fn get_ieee_address(&self) -> Result<IeeeAddress, Error> {
        let (response, receiver) = channel();
        self.send(Message::GetIeeeAddress { response }).await?;
        receiver.await?
    }

    /// Scan for available networks.
    ///
    /// # Errors
    ///
    /// Returns an error if the operation fails.
    #[cfg(feature = "coordinator")]
    pub async fn scan_networks(
        &self,
        channel_mask: ChannelMask,
        duration: ScanDuration,
    ) -> Result<Vec<FoundNetwork>, Error> {
        let (response, receiver) = channel();
        self.send(Message::ScanNetworks {
            channel_mask,
            duration,
            response,
        })
        .await?;
        receiver.await?
    }

    /// Scan channels for activity.
    ///
    /// # Errors
    ///
    /// Returns an error if the operation fails.
    #[cfg(feature = "coordinator")]
    pub async fn scan_channels(
        &self,
        channel_mask: ChannelMask,
        duration: ScanDuration,
    ) -> Result<Vec<ScannedChannel>, Error> {
        let (response, receiver) = channel();
        self.send(Message::ScanChannels {
            channel_mask,
            duration,
            response,
        })
        .await?;
        receiver.await?
    }

    /// Allow devices to join the network for the specified duration.
    ///
    /// # Returns
    ///
    /// Returns the actual duration for which joining is allowed. This may be less than the
    /// requested duration if the request exceeds the backend's maximum.
    ///
    /// # Errors
    ///
    /// Returns an error if the operation fails.
    #[cfg(feature = "coordinator")]
    pub async fn allow_joins(&self, duration: Duration) -> Result<Duration, Error> {
        let (response, receiver) = channel();
        self.send(Message::AllowJoins { duration, response })
            .await?;
        receiver.await?
    }

    /// Send a route request with the specified radius.
    ///
    /// # Errors
    ///
    /// Returns an error if the operation fails.
    #[cfg(feature = "coordinator")]
    pub async fn route_request(&self, radius: u8) -> Result<(), Error> {
        let (response, receiver) = channel();
        self.send(Message::RouteRequest { radius, response })
            .await?;
        receiver.await?
    }

    /// Return the backend's configured ownership of ZDO address discovery.
    #[must_use]
    pub const fn address_discovery_mode(&self) -> AddressDiscoveryMode {
        self.address_discovery_mode
    }

    /// Return the backend's basic ZDP Network Update service declaration.
    #[must_use]
    pub const fn basic_network_update_mode(&self) -> BasicNetworkUpdateMode {
        self.network_update_capabilities.basic
    }

    /// Return the backend's Network Update capabilities captured during actor construction.
    #[must_use]
    pub const fn network_update_capabilities(&self) -> NetworkUpdateCapabilities {
        self.network_update_capabilities
    }

    /// Read the local neighbor table and APS payload budget for a ZDP address response.
    ///
    /// # Errors
    ///
    /// Returns an error if the operation is unavailable or fails.
    #[cfg(feature = "coordinator")]
    pub async fn address_discovery(
        &self,
        destination: NetworkAddress,
    ) -> Result<AddressDiscovery, Error> {
        let (response, receiver) = channel();
        self.send(Message::AddressDiscovery {
            destination,
            response,
        })
        .await?;
        receiver.await?
    }

    /// Scope delegated address handoffs and Network Updates sent through this handle.
    #[must_use]
    pub fn with_zdp_operation_scope(mut self, scope: ZdpOperationScope) -> Self {
        self.zdp_operation_scope = Some(scope);
        self
    }

    /// Return whether delegated work sent through this handle has been revoked.
    #[must_use]
    pub fn zdp_operation_revoked(&self) -> bool {
        self.zdp_operation_scope
            .as_ref()
            .is_some_and(ZdpOperationScope::is_revoked)
    }

    /// Return the network lifetime for ZDP operations submitted through this handle.
    #[must_use]
    pub const fn zdp_operation_scope(&self) -> Option<&ZdpOperationScope> {
        self.zdp_operation_scope.as_ref()
    }

    /// Hand a delegated ZDO address request back to the firmware.
    ///
    /// # Errors
    ///
    /// Returns an error if the driver cannot accept the handoff or its scope has ended.
    /// Once the driver starts the handoff, firmware may finish processing after caller cancellation.
    #[cfg(feature = "coordinator")]
    pub async fn handle_address_discovery(
        &self,
        request: AddressDiscoveryRequest,
    ) -> Result<(), Error> {
        let (response, receiver) = channel();
        self.send(Message::HandleAddressDiscovery {
            request,
            scope: self.zdp_operation_scope.clone(),
            response,
        })
        .await?;
        receiver.await?
    }

    /// Perform a ZDP Network Update delegated by the NCP.
    ///
    /// # Errors
    ///
    /// Returns an error if the backend cannot process the update or its scope has ended.
    /// A driver operation already started may finish after caller cancellation.
    #[cfg(feature = "coordinator")]
    pub async fn network_update(
        &self,
        request: NetworkUpdateRequest,
    ) -> Result<NetworkUpdateOutcome, Error> {
        let (response, receiver) = channel();
        self.send(Message::NetworkUpdate {
            request,
            scope: self.zdp_operation_scope.clone(),
            response,
        })
        .await?;
        receiver.await?
    }

    /// Get the IEEE address of the device with the specified short ID.
    ///
    /// # Errors
    ///
    /// Returns an error if the operation fails.
    #[cfg(feature = "coordinator")]
    pub async fn short_id_to_ieee_address(&self, short_id: Device) -> Result<IeeeAddress, Error> {
        let (response, receiver) = channel();
        self.send(Message::TranslateIeeeAddress { short_id, response })
            .await?;
        receiver.await?
    }

    /// Get the short ID of the device with the specified IEEE address.
    ///
    /// # Errors
    ///
    /// Returns an error if the operation fails.
    #[cfg(feature = "coordinator")]
    pub async fn ieee_address_to_short_id(
        &self,
        ieee_address: IeeeAddress,
    ) -> Result<Device, Error> {
        let (response, receiver) = channel();
        self.send(Message::TranslateShortId {
            ieee_address,
            response,
        })
        .await?;
        receiver.await?
    }

    /// Submit an APS data-service request with its assigned frame counter.
    ///
    /// Success means the hardware backend accepted the request. APS completion is reported
    /// independently through [`crate::ApsdeEvent::DataConfirm`].
    ///
    /// # Errors
    ///
    /// Returns an error if the command cannot be handed to the driver actor or the backend rejects
    /// the request. A scoped reply also fails if its network was revoked before driver admission.
    /// Callers assigning their own counters are responsible for synchronizing with any other use of
    /// this NCP, including outstanding confirmations before handing it to a managed coordinator.
    #[cfg(feature = "coordinator")]
    pub async fn transmit(&self, request: DataRequest<Bytes>, counter: u8) -> Result<(), Error> {
        let (response, receiver) = channel();
        let message = match &self.zdp_operation_scope {
            Some(scope) => Message::TransmitZdpReply {
                request: Box::new(request),
                counter,
                scope: scope.clone(),
                response,
            },
            None => Message::Transmit {
                request,
                counter,
                response,
            },
        };
        self.send(message).await?;
        receiver.await??;
        Ok(())
    }

    /// Claim the NCP's managed APS session for one coordinator runtime.
    ///
    /// # Errors
    /// Returns an error while another coordinator owns the session.
    #[cfg(feature = "coordinator")]
    pub fn claim_aps_session(&self) -> Result<ApsSessionGuard, Error> {
        self.aps_sessions.claim()
    }

    /// Submit an APS request with a reservation that survives the calling coordinator.
    ///
    /// # Errors
    /// Returns an error if the submission is cancelled, rejected, or the driver is unavailable.
    #[cfg(feature = "coordinator")]
    pub async fn transmit_reserved(
        &self,
        request: DataRequest<Bytes>,
        reservation: ApsReservation,
    ) -> Result<(), Error> {
        if !self.aps_sessions.owns(&reservation) {
            return Err(Error::InvalidApsReservation);
        }
        let (response, receiver) = channel();
        self.send(Message::TransmitReserved {
            request: Box::new(ReservedApsRequest {
                request,
                reservation,
                scope: self.zdp_operation_scope.clone(),
            }),
            response,
        })
        .await?;
        receiver.await?
    }
}

/// A weak handle on the NCP that does not keep the driver actor channel open.
#[derive(Clone, Debug)]
pub struct WeakNcpHandle {
    sender: WeakSender<Message>,
    #[cfg(feature = "coordinator")]
    aps_sessions: ApsSessions,
    address_discovery_mode: AddressDiscoveryMode,
    network_update_capabilities: NetworkUpdateCapabilities,
    zdp_operation_scope: Option<ZdpOperationScope>,
}

impl WeakNcpHandle {
    /// Attempt to upgrade this weak handle.
    #[must_use]
    pub fn upgrade(&self) -> Option<NcpHandle> {
        Some(NcpHandle {
            sender: self.sender.upgrade()?,
            #[cfg(feature = "coordinator")]
            aps_sessions: self.aps_sessions.clone(),
            address_discovery_mode: self.address_discovery_mode,
            network_update_capabilities: self.network_update_capabilities,
            zdp_operation_scope: self.zdp_operation_scope.clone(),
        })
    }
}
