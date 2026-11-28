use std::num::NonZeroUsize;
use std::time::Duration;

use bytes::Bytes;
use tokio::sync::mpsc::Receiver;
use tokio::sync::oneshot::Sender;
use zb_aps::apsde::{DataRequest, NetworkAddress};
use zb_core::IeeeAddress;
use zb_core::short_id::Device;
use zb_zdp::SimpleDescriptor;

pub use self::backup::{ActorBuilder, BackupDisabled, BackupEnabled, NetworkDump, NetworkRestore};
use self::backup::{DumpDispatch, RestoreDispatch};
use self::network_updates::NetworkUpdateDispatch;
pub use self::network_updates::{
    DelegatedNetworkUpdates, LegacyNetworkUpdates, RegisteredNetworkUpdates,
};
use crate::common::message::Message;
#[cfg(feature = "coordinator")]
use crate::common::message::ReservedApsRequest;
use crate::{
    AddressDiscovery, AddressDiscoveryMode, AddressDiscoveryRequest, BackupCapabilities,
    BasicNetworkUpdateMode, ChannelMask, EnhancedNetworkUpdateMode, Error, FoundNetwork, NcpHandle,
    NetworkUpdateBands, NetworkUpdateOutcome, NetworkUpdateRequest, Operation, ScanDuration,
    ScannedChannel, ZdpOperationScope,
};

mod backup;
mod network_updates;

/// A common Zigbee NCP driver interface.
pub trait Driver: Send + 'static {
    /// Return the local application endpoints provided by the NCP.
    ///
    /// Every driver must implement this method and return a [`SimpleDescriptor`] for each endpoint
    /// exposed to the Zigbee network. Each descriptor supplies the endpoint ID, profile, device ID,
    /// application version, and input and output cluster lists used by coordinator-level ZDP and
    /// binding operations.
    ///
    /// # Errors
    ///
    /// Returns an error if the NCP cannot provide its local endpoint descriptors.
    fn get_endpoints(&self) -> impl Future<Output = Result<Box<[SimpleDescriptor]>, Error>> + Send;

    /// Declare who processes both ZDO address discovery commands for this driver instance.
    ///
    /// The default assumes the firmware processes these commands itself. Drivers reporting
    /// [`AddressDiscoveryMode::Host`] must implement [`Self::address_discovery`]. Drivers with
    /// neither capability report [`AddressDiscoveryMode::Unavailable`]. The coordinator uses
    /// the indication's response-required flag to determine ownership of each request and can
    /// use an available snapshot for delegated requests from drivers using the default mode.
    fn address_discovery_mode(&self) -> AddressDiscoveryMode {
        AddressDiscoveryMode::Firmware
    }

    /// Read the local neighbor table and available APS payload length for a ZDP address response.
    ///
    /// Drivers that delegate address discovery replies to the host implement this operation
    /// to support extended responses and ensure that lookups only match local or End Device
    /// neighbor addresses. The ASDU budget must account for the security and routing overhead
    /// for a unicast ZDP response to the given destination.
    ///
    /// # Errors
    ///
    /// Returns [`Error::Unsupported`] by default, or a backend error if the operation fails.
    fn address_discovery(
        &mut self,
        _destination: NetworkAddress,
    ) -> impl Future<Output = Result<AddressDiscovery, Error>> + Send {
        async { Err(Error::Unsupported(Operation::AddressDiscovery)) }
    }

    /// Offer a request already delegated to the host back to firmware for native processing.
    ///
    /// Success transfers ownership, including the decision to suppress a reply. This requires
    /// an explicit native firmware operation for the request and must preserve the sender,
    /// broadcast delivery, and sequence number. Automatic handling of new indications by
    /// firmware alone does not support this operation.
    ///
    /// # Errors
    ///
    /// Returns an error if native processing is unavailable or the handoff fails.
    fn handle_address_discovery(
        &mut self,
        _request: AddressDiscoveryRequest,
    ) -> impl Future<Output = Result<(), Error>> + Send {
        async { Err(Error::Unsupported(Operation::HandleAddressDiscovery)) }
    }

    /// Declare how this backend provides basic ZDP Network Updates.
    ///
    /// By default firmware owns the service. A driver that delegates basic requests implements
    /// [`Self::network_update`] and declares [`BasicNetworkUpdateMode::Delegated`]. The mode is
    /// captured when building the actor. The indication still decides ownership per request.
    fn basic_network_update_mode(&self) -> BasicNetworkUpdateMode {
        BasicNetworkUpdateMode::Firmware
    }

    /// Declare the radio bands that the NCP supports for Network Update service.
    fn network_update_bands(&self) -> Option<NetworkUpdateBands> {
        None
    }

    /// Declare Enhanced Network Update server availability and ownership.
    fn enhanced_network_update_mode(&self) -> EnhancedNetworkUpdateMode {
        EnhancedNetworkUpdateMode::Unknown
    }

    /// Process a delegated ZDP Network Update on the local interfaces.
    ///
    /// Check supported channels, the pending authorized channel change, and the Trust Center
    /// network manager restriction according to Zigbee Core section 2.4.3.3.9.2 before mutating
    /// network state. A successful change or a scan count of zero needs no notification. An energy
    /// scan report uses the actual MAC status, energy values, and network transmission counters.
    /// A driver that handles the request in firmware indicates firmware ownership in its APS event.
    /// Basic requests are mandatory for 2.4 GHz backends. A backend may return unsupported for
    /// enhanced requests when the enhanced server is absent.
    ///
    /// # Errors
    ///
    /// Returns an error when this operation is unsupported or cannot be completed by the backend.
    fn network_update(
        &mut self,
        _request: NetworkUpdateRequest,
    ) -> impl Future<Output = Result<NetworkUpdateOutcome, Error>> + Send {
        async { Err(Error::Unsupported(Operation::NetworkUpdate)) }
    }

    /// Get the PAN ID of the network.
    ///
    /// # Errors
    ///
    /// Returns an error if the operation fails.
    fn get_pan_id(&mut self) -> impl Future<Output = Result<u16, Error>> + Send;

    /// Get the IEEE address of the coordinator.
    ///
    /// # Errors
    ///
    /// Returns an error if the operation fails.
    fn get_ieee_address(&mut self) -> impl Future<Output = Result<IeeeAddress, Error>> + Send;

    /// Scan for available networks.
    ///
    /// # Parameters
    ///
    /// - `channel_mask`: Validated channel-page-zero channels to scan.
    /// - `duration`: Zigbee scan-duration exponent.
    ///
    /// # Errors
    ///
    /// Returns an error if the operation fails.
    fn scan_networks(
        &mut self,
        channel_mask: ChannelMask,
        duration: ScanDuration,
    ) -> impl Future<Output = Result<Vec<FoundNetwork>, Error>> + Send;

    /// Scan channels for activity.
    ///
    /// # Parameters
    ///
    /// - `channel_mask`: Validated channel-page-zero channels to scan.
    /// - `duration`: Zigbee scan-duration exponent.
    ///
    /// # Errors
    ///
    /// Returns an error if the operation fails.
    fn scan_channels(
        &mut self,
        channel_mask: ChannelMask,
        duration: ScanDuration,
    ) -> impl Future<Output = Result<Vec<ScannedChannel>, Error>> + Send;

    /// Allow devices to join the network for the specified duration.
    ///
    /// # Returns
    ///
    /// Returns the actual duration for which joining is allowed.
    /// This may be less than the requested duration if the requested
    /// duration is longer than the maximum allowed duration.
    ///
    /// # Errors
    ///
    /// Returns an error if the operation fails.
    fn allow_joins(
        &mut self,
        duration: Duration,
    ) -> impl Future<Output = Result<Duration, Error>> + Send;

    /// Send a route request.
    ///
    /// # Errors
    ///
    /// Returns an error if the operation fails.
    fn route_request(&mut self, radius: u8) -> impl Future<Output = Result<(), Error>> + Send;

    /// Get the IEEE address of the device with the specified short ID.
    ///
    /// # Errors
    ///
    /// Returns an error if the operation fails.
    fn short_id_to_ieee_address(
        &mut self,
        short_id: Device,
    ) -> impl Future<Output = Result<IeeeAddress, Error>> + Send;

    /// Get the short ID of the device with the specified IEEE address.
    ///
    /// # Errors
    ///
    /// Returns an error if the operation fails.
    fn ieee_address_to_short_id(
        &mut self,
        ieee_address: IeeeAddress,
    ) -> impl Future<Output = Result<Device, Error>> + Send;

    /// Start transmitting an APS data-service request.
    ///
    /// Returning success means the backend accepted the request. If the request
    /// requests an APS acknowledgement, the backend later reports completion through
    /// [`crate::ApsdeEvent::DataConfirm`] using the APS counter supplied with the request.
    ///
    /// # Errors
    ///
    /// Returns an error if the backend does not accept the request.
    fn transmit(
        &mut self,
        request: DataRequest<Bytes>,
        counter: u8,
    ) -> impl Future<Output = Result<(), Error>> + Send;

    /// Configure optional network dump and restore dispatch for this driver actor.
    fn actor_builder(self, channel_capacity: NonZeroUsize) -> ActorBuilder<Self>
    where
        Self: Sized,
    {
        ActorBuilder::new(self, channel_capacity)
    }

    /// Convert this driver into an actor handle and its driving future.
    ///
    /// The returned future must be spawned or otherwise continuously polled.
    /// It resolves with the driver after every strong [`NcpHandle`] has been
    /// dropped.
    fn into_actor(
        self,
        channel_capacity: NonZeroUsize,
    ) -> (NcpHandle, impl Future<Output = Self> + Send)
    where
        Self: Sized,
    {
        self.actor_builder(channel_capacity).build()
    }
}

async fn serve<T, Dump, Restore, Updates>(mut driver: T, mut receiver: Receiver<Message>) -> T
where
    T: Driver,
    Dump: DumpDispatch<T>,
    Restore: RestoreDispatch<T>,
    Updates: NetworkUpdateDispatch<T>,
{
    while let Some(message) = receiver.recv().await {
        dispatch::<T, Dump, Restore, Updates>(&mut driver, message).await;
    }
    driver
}

async fn dispatch<T, Dump, Restore, Updates>(driver: &mut T, message: Message)
where
    T: Driver,
    Dump: DumpDispatch<T>,
    Restore: RestoreDispatch<T>,
    Updates: NetworkUpdateDispatch<T>,
{
    match message {
        Message::GetBackupCapabilities { response } => response
            .send(Ok(BackupCapabilities::new(Dump::ENABLED, Restore::ENABLED)))
            .unwrap_or_else(drop),
        Message::DumpNetwork { response } => {
            response.send(Dump::dump(driver).await).unwrap_or_else(drop);
        }
        Message::RestoreNetwork { request, response } => response
            .send(Restore::restore(driver, request.backup, request.options).await)
            .unwrap_or_else(drop),
        Message::GetEndpoints { response } => response
            .send(driver.get_endpoints().await)
            .unwrap_or_else(drop),
        Message::GetPanId { response } => response
            .send(driver.get_pan_id().await)
            .unwrap_or_else(drop),
        Message::GetIeeeAddress { response } => response
            .send(driver.get_ieee_address().await)
            .unwrap_or_else(drop),
        Message::ScanNetworks {
            channel_mask,
            duration,
            response,
        } => response
            .send(driver.scan_networks(channel_mask, duration).await)
            .unwrap_or_else(drop),
        Message::ScanChannels {
            channel_mask,
            duration,
            response,
        } => response
            .send(driver.scan_channels(channel_mask, duration).await)
            .unwrap_or_else(drop),
        Message::AllowJoins { duration, response } => response
            .send(driver.allow_joins(duration).await)
            .unwrap_or_else(drop),
        Message::RouteRequest { radius, response } => response
            .send(driver.route_request(radius).await)
            .unwrap_or_else(drop),
        Message::AddressDiscovery {
            destination,
            response,
        } => response
            .send(driver.address_discovery(destination).await)
            .unwrap_or_else(drop),
        Message::HandleAddressDiscovery {
            request,
            scope,
            response,
        } => {
            serve_zdp_operation(scope.as_ref(), response, async {
                driver.handle_address_discovery(request).await
            })
            .await;
        }
        Message::NetworkUpdate {
            request,
            scope,
            response,
        } => {
            serve_zdp_operation(scope.as_ref(), response, Updates::handle(driver, request)).await;
        }
        Message::TranslateIeeeAddress { short_id, response } => response
            .send(driver.short_id_to_ieee_address(short_id).await)
            .unwrap_or_else(drop),
        Message::TranslateShortId {
            ieee_address,
            response,
        } => response
            .send(driver.ieee_address_to_short_id(ieee_address).await)
            .unwrap_or_else(drop),
        Message::Transmit {
            request,
            counter,
            response,
        } => response
            .send(driver.transmit(request, counter).await)
            .unwrap_or_else(drop),
        Message::TransmitZdpReply {
            request,
            counter,
            scope,
            response,
        } => response
            .send(transmit_zdp_reply(driver, *request, counter, &scope).await)
            .unwrap_or_else(drop),
        #[cfg(feature = "coordinator")]
        Message::TransmitReserved { request, response } => {
            transmit_reserved(driver, *request, response).await;
        }
    }
}

#[cfg(all(test, feature = "coordinator"))]
mod tests;

#[cfg(feature = "coordinator")]
async fn transmit_reserved<D>(
    driver: &mut D,
    request: ReservedApsRequest,
    response: Sender<Result<(), Error>>,
) where
    D: Driver,
{
    let result = if response.is_closed() {
        Err(Error::ActorUnavailable)
    } else if let Err(error) = request.reservation.admit(request.scope.as_ref()) {
        Err(error)
    } else {
        let result = driver
            .transmit(request.request, request.reservation.counter())
            .await;
        request.reservation.finish(result.is_ok());
        result
    };
    drop(request.reservation);
    response.send(result).unwrap_or_else(drop);
}

async fn transmit_zdp_reply<D>(
    driver: &mut D,
    request: DataRequest<Bytes>,
    counter: u8,
    scope: &ZdpOperationScope,
) -> Result<(), Error>
where
    D: Driver,
{
    if scope.is_revoked() {
        return Err(Error::ZdpOperationCancelled);
    }
    // APS needs actual acceptance so it can keep an admitted counter until confirmation.
    driver.transmit(request, counter).await
}

async fn serve_zdp_operation<T, F>(
    scope: Option<&ZdpOperationScope>,
    response: Sender<Result<T, Error>>,
    operation: F,
) where
    F: Future<Output = Result<T, Error>>,
{
    if response.is_closed() {
        return;
    }

    let is_revoked = || scope.is_some_and(ZdpOperationScope::is_revoked);
    // The scope check is the admission point into the driver. Its future can run
    // to completion after admission so cancellation cannot interrupt hardware changes.
    let result = if is_revoked() {
        Err(Error::ZdpOperationCancelled)
    } else {
        operation.await
    };
    let result = if is_revoked() {
        Err(Error::ZdpOperationCancelled)
    } else {
        result
    };
    response.send(result).unwrap_or_else(drop);
}
