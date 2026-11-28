//! State used while serving incoming ZDP requests.

use le_stream::ToLeStream;
use log::{error, warn};
use tokio::sync::mpsc::WeakSender;
use zb_aps::apsde::{IndividualEndpoint, NetworkAddress, NetworkDestination, RequestDestination};
use zb_core::node::Descriptor;
use zb_core::short_id::Device;
use zb_core::{ByteSizedVec, ClusterSpecific, Endpoint, Profile};
use zb_hw::{
    AddressDiscovery, AddressDiscoveryCommand, AddressDiscoveryRequest, EnhancedNetworkUpdateMode,
    NcpHandle, NetworkUpdateCommand, NetworkUpdateOutcome, NetworkUpdateRequest, Operation,
    ZdpOperationScope,
};
use zb_zdp::{
    ActiveEpReq, ActiveEpRsp, AddressResponseFailure, Command, DeviceAndServiceDiscovery, Frame,
    IeeeAddrReq, IeeeAddrRsp, IeeeAddrRspResponse, MatchDescReq, MatchDescRsp,
    MgmtNwkBeaconSurveyRsp, MgmtNwkEnhancedUpdateNotify, MgmtNwkUpdateNotify, MgmtPermitJoiningRsp,
    NetworkManagement, NodeDescReq, NodeDescRsp, NwkAddrReq, NwkAddrRsp, NwkAddrRspResponse,
    PowerDescReq, PowerDescRsp, RequestType, SimpleDescReq, SimpleDescRsp, Status,
    SystemServerDiscoveryReq, SystemServerDiscoveryRsp,
};

use super::Message;
use super::discovery::{
    DescriptorTarget, LOCAL_NWK_ADDRESS, active_endpoints, address_response_fits,
    associated_device_page, descriptor_target, matching_server_mask, simple_descriptor,
};
use super::match_desc::{
    Action as MatchDescAction, action as match_desc_action, local_response as local_match_response,
    matching_endpoints,
};
use super::node_desc::{
    Action as NodeDescAction, action as node_desc_action, response_tlvs, unavailable_child_status,
};
use crate::aps::{Aps, Metadata, TransmissionResponse};
use crate::event::EventSink;
use crate::runtime::spawn;
use crate::{Error, Event, Network, NetworkError};

/// Cloneable context used by bounded background ZDP request-serving operations.
#[derive(Clone, Debug)]
pub(super) struct Server {
    ncp: NcpHandle,
    aps: Aps,
    descriptor: Descriptor,
    inbox: WeakSender<Message>,
    events: EventSink,
}

/// A received ZDP request that may require asynchronous NCP or APS work.
#[derive(Debug)]
pub(super) struct ServerRequest {
    source: NetworkAddress,
    request_was_broadcast: bool,
    sequence: u8,
    command: Command,
}

/// Construction and dispatch of incoming ZDP requests.
impl Server {
    /// Create a server context for background request handling.
    pub(super) const fn new(
        ncp: NcpHandle,
        aps: Aps,
        descriptor: Descriptor,
        inbox: WeakSender<Message>,
        events: EventSink,
    ) -> Self {
        Self {
            ncp,
            aps,
            descriptor,
            inbox,
            events,
        }
    }

    /// Bind this server operation to the network that delivered its request.
    pub(super) fn with_scope(mut self, scope: ZdpOperationScope) -> Self {
        self.ncp = self.ncp.with_zdp_operation_scope(scope);
        self
    }

    /// Dispatch a received request to its command-specific handler.
    pub(super) async fn handle(&self, request: ServerRequest) {
        if self.ncp.zdp_operation_revoked() {
            return;
        }
        let ServerRequest {
            source,
            request_was_broadcast,
            sequence,
            command,
        } = request;

        match command {
            Command::DeviceAndServiceDiscovery(DeviceAndServiceDiscovery::NwkAddrReq(request)) => {
                self.handle_address_discovery(AddressDiscoveryRequest {
                    source,
                    broadcast: request_was_broadcast,
                    sequence,
                    command: AddressDiscoveryCommand::Network(*request),
                })
                .await;
            }
            Command::DeviceAndServiceDiscovery(DeviceAndServiceDiscovery::IeeeAddrReq(request)) => {
                self.handle_address_discovery(AddressDiscoveryRequest {
                    source,
                    broadcast: request_was_broadcast,
                    sequence,
                    command: AddressDiscoveryCommand::Ieee(*request),
                })
                .await;
            }
            Command::DeviceAndServiceDiscovery(DeviceAndServiceDiscovery::PowerDescReq(
                request,
            )) => {
                self.handle_power_desc_req(source, sequence, *request).await;
            }
            Command::DeviceAndServiceDiscovery(DeviceAndServiceDiscovery::SimpleDescReq(
                request,
            )) => {
                self.handle_simple_desc_req(source, sequence, *request)
                    .await;
            }
            Command::DeviceAndServiceDiscovery(DeviceAndServiceDiscovery::ActiveEpReq(request)) => {
                self.handle_active_ep_req(source, sequence, *request).await;
            }
            Command::DeviceAndServiceDiscovery(DeviceAndServiceDiscovery::MatchDescReq(
                request,
            )) => {
                self.handle_match_desc_req(source, request_was_broadcast, sequence, *request)
                    .await;
            }
            Command::DeviceAndServiceDiscovery(DeviceAndServiceDiscovery::NodeDescReq(request)) => {
                self.handle_node_desc_req(source, sequence, *request).await;
            }
            Command::DeviceAndServiceDiscovery(
                DeviceAndServiceDiscovery::SystemServerDiscoveryReq(request),
            ) => {
                self.handle_system_server_discovery_req(source, sequence, *request)
                    .await;
            }
            Command::NetworkManagement(command) => {
                self.handle_network_management(source, request_was_broadcast, sequence, command)
                    .await;
            }
            _ => unreachable!("only recognized ZDP server requests are spawned"),
        }
    }

    async fn handle_network_management(
        &self,
        source: NetworkAddress,
        request_was_broadcast: bool,
        sequence: u8,
        command: NetworkManagement,
    ) {
        match command {
            NetworkManagement::MgmtNwkBeaconSurveyReq(request) => {
                if !request_was_broadcast {
                    let status = request.validate().err().unwrap_or(Status::NotPermitted);
                    if status == Status::InvalidTlv {
                        warn!(
                            "Discarding a Beacon Survey request with an invalid configuration TLV"
                        );
                        return;
                    }
                    if let Some(response) = MgmtNwkBeaconSurveyRsp::new(Err(status)) {
                        self.respond_to_source(
                            source,
                            sequence,
                            response,
                            "Mgmt_NWK_Beacon_Survey_rsp",
                        )
                        .await;
                    }
                }
            }
            NetworkManagement::MgmtNwkUpdateReq(request) => {
                self.handle_network_update(
                    source,
                    request_was_broadcast,
                    sequence,
                    NetworkUpdateCommand::Basic(request),
                )
                .await;
            }
            NetworkManagement::MgmtNwkEnhancedUpdateReq(request) => {
                self.handle_network_update(
                    source,
                    request_was_broadcast,
                    sequence,
                    NetworkUpdateCommand::Enhanced(request),
                )
                .await;
            }
            NetworkManagement::MgmtPermitJoiningReq(_) => {
                self.handle_mgmt_permit_joining_req(source, request_was_broadcast, sequence)
                    .await;
            }
            _ => unreachable!("only recognized ZDP management requests are spawned"),
        }
    }

    async fn handle_network_update(
        &self,
        source: NetworkAddress,
        broadcast: bool,
        sequence: u8,
        command: NetworkUpdateCommand,
    ) {
        let enhanced = matches!(command, NetworkUpdateCommand::Enhanced(_));
        let is_scan = command.scan_duration().is_scan();
        if broadcast && is_scan {
            return;
        }

        let (status, channels, total, failures, energies) = if enhanced
            && self.ncp.network_update_capabilities().enhanced
                == EnhancedNetworkUpdateMode::Unavailable
        {
            (Status::NotSupported.into(), 0, 0, 0, ByteSizedVec::new())
        } else if let Err(status) = command.validate() {
            (status.into(), 0, 0, 0, ByteSizedVec::new())
        } else {
            match self
                .ncp
                .network_update(NetworkUpdateRequest {
                    source,
                    broadcast,
                    command,
                })
                .await
            {
                Ok(NetworkUpdateOutcome::Rejected(reason)) => {
                    (reason.status().into(), 0, 0, 0, ByteSizedVec::new())
                }
                Ok(NetworkUpdateOutcome::Scan(scan)) if is_scan => {
                    let (total, failures) = scan.transmission_counts();
                    let energies = scan.energy_values().iter().copied().collect();
                    (
                        scan.status(),
                        scan.scanned_channels().bits(),
                        total,
                        failures,
                        energies,
                    )
                }
                Ok(NetworkUpdateOutcome::Scan(_)) => {
                    error!("NCP returned an energy scan for a ZDP network change");
                    return;
                }
                Ok(NetworkUpdateOutcome::NoReply) | Err(zb_hw::Error::ZdpOperationCancelled) => {
                    return;
                }
                Err(zb_hw::Error::Unsupported(
                    Operation::NetworkUpdate | Operation::EnhancedNetworkUpdate,
                )) if enhanced => (Status::NotSupported.into(), 0, 0, 0, ByteSizedVec::new()),
                Err(zb_hw::Error::Unsupported(
                    Operation::NetworkUpdate | Operation::BasicNetworkUpdate,
                )) if !enhanced => {
                    error!(
                        "Driver cannot process a delegated basic ZDP Network Update from {source:?}"
                    );
                    self.events.emit(Event::Network(Network::Error(
                        NetworkError::BasicNetworkUpdateUnavailable,
                    )));
                    return;
                }
                Err(error) => {
                    error!(
                        "Unable to execute delegated ZDP network update from {source:?}: {error}"
                    );
                    return;
                }
            }
        };

        if broadcast {
            return;
        }
        if enhanced {
            let Ok(response) =
                MgmtNwkEnhancedUpdateNotify::try_new(status, channels, total, failures, energies)
            else {
                error!("Invalid Enhanced Network Update scan report for {source:?}");
                return;
            };
            self.respond_to_source(
                source,
                sequence,
                response,
                MgmtNwkEnhancedUpdateNotify::NAME,
            )
            .await;
        } else {
            let Ok(response) =
                MgmtNwkUpdateNotify::try_new(status, channels, total, failures, energies)
            else {
                error!("Invalid Network Update scan report for {source:?}");
                return;
            };
            self.respond_to_source(source, sequence, response, MgmtNwkUpdateNotify::NAME)
                .await;
        }
    }

    async fn handle_address_discovery(&self, request: AddressDiscoveryRequest) {
        match self.ncp.address_discovery(request.source).await {
            Ok(discovery) => {
                let handled = match &request.command {
                    AddressDiscoveryCommand::Network(command) => {
                        self.try_handle_nwk_addr_req(
                            request.source,
                            request.broadcast,
                            request.sequence,
                            command,
                            &discovery,
                        )
                        .await
                    }
                    AddressDiscoveryCommand::Ieee(command) => {
                        self.try_handle_ieee_addr_req(
                            request.source,
                            request.sequence,
                            command,
                            &discovery,
                        )
                        .await
                    }
                };
                if handled {
                    return;
                }
                warn!(
                    "NCP address discovery ASDU budget of {} bytes is too small for the selected reply",
                    discovery.max_asdu_length
                );
            }
            Err(error) => warn!("NCP address discovery data is unavailable: {error}"),
        }

        let source = request.source;
        let seq = request.sequence;
        match self.ncp.handle_address_discovery(request).await {
            Ok(()) | Err(zb_hw::Error::ZdpOperationCancelled) => {}
            Err(error) => error!(
                "Unable to serve delegated ZDP address discovery from {source:?}, sequence {seq}: {error}"
            ),
        }
    }

    /// Handle the request or return false when the reply needs a larger ASDU.
    async fn try_handle_nwk_addr_req(
        &self,
        source: NetworkAddress,
        broadcast: bool,
        seq: u8,
        request: &NwkAddrReq,
        discovery: &AddressDiscovery,
    ) -> bool {
        let ieee_addr_remote_dev = request.ieee_addr();
        let address = if ieee_addr_remote_dev == discovery.local_ieee_address {
            Some(LOCAL_NWK_ADDRESS)
        } else {
            discovery
                .associated_devices
                .iter()
                .find(|device| device.ieee_address == ieee_addr_remote_dev)
                .map(|device| device.short_id.as_u16())
        };
        let response = match (address, request.request_type()) {
            (None, _) | (_, Err(_)) if broadcast => return true,
            (None, _) => Err(AddressResponseFailure {
                status: Status::DeviceNotFound,
                ieee_addr_remote_dev,
                nwk_addr_remote_dev: AddressResponseFailure::UNKNOWN_NETWORK_ADDRESS,
            }),
            (Some(nwk_addr_remote_dev), Err(_)) => Err(AddressResponseFailure {
                status: Status::InvalidRequestType,
                ieee_addr_remote_dev,
                nwk_addr_remote_dev,
            }),
            (Some(nwk_addr_remote_dev), Ok(RequestType::SingleDeviceResponse)) => {
                Ok(NwkAddrRspResponse::Single {
                    ieee_addr_remote_dev,
                    nwk_addr_remote_dev,
                })
            }
            (Some(_), Ok(RequestType::ExtendedResponse)) => {
                let start_index = request.start_index();
                Ok(NwkAddrRspResponse::Extended {
                    ieee_addr_remote_dev: discovery.local_ieee_address,
                    nwk_addr_remote_dev: LOCAL_NWK_ADDRESS,
                    start_index,
                    nwk_addr_assoc_dev_list: associated_device_page(discovery, start_index),
                })
            }
        };

        let response = NwkAddrRsp::new(response);
        if !address_response_fits(discovery, response.associated_devices().is_some()) {
            return false;
        }
        self.respond_to_source(source, seq, response, NwkAddrRsp::NAME)
            .await;
        true
    }

    /// Handle the request or return false when the reply needs a larger ASDU.
    async fn try_handle_ieee_addr_req(
        &self,
        source: NetworkAddress,
        seq: u8,
        request: &IeeeAddrReq,
        discovery: &AddressDiscovery,
    ) -> bool {
        let nwk_addr_remote_dev = request.nwk_addr_of_interest();
        let address = if nwk_addr_remote_dev == LOCAL_NWK_ADDRESS {
            Some(discovery.local_ieee_address)
        } else {
            discovery
                .associated_devices
                .iter()
                .find(|device| device.short_id.as_u16() == nwk_addr_remote_dev)
                .map(|device| device.ieee_address)
        };
        let response = match (address, RequestType::try_from(request.request_type())) {
            (None, _) => Err(AddressResponseFailure {
                status: Status::DeviceNotFound,
                ieee_addr_remote_dev: AddressResponseFailure::UNKNOWN_IEEE_ADDRESS,
                nwk_addr_remote_dev,
            }),
            (Some(_), Err(_)) => Err(AddressResponseFailure {
                status: Status::InvalidRequestType,
                ieee_addr_remote_dev: discovery.local_ieee_address,
                nwk_addr_remote_dev: LOCAL_NWK_ADDRESS,
            }),
            (Some(ieee_addr_remote_dev), Ok(RequestType::SingleDeviceResponse)) => {
                Ok(IeeeAddrRspResponse::Single {
                    ieee_addr_remote_dev,
                    nwk_addr_remote_dev,
                })
            }
            (Some(_), Ok(RequestType::ExtendedResponse)) => {
                let start_index = request.start_index();
                Ok(IeeeAddrRspResponse::Extended {
                    ieee_addr_remote_dev: discovery.local_ieee_address,
                    nwk_addr_remote_dev: LOCAL_NWK_ADDRESS,
                    start_index,
                    nwk_addr_assoc_dev_list: associated_device_page(discovery, start_index),
                })
            }
        };

        let response = IeeeAddrRsp::new(response);
        if !address_response_fits(discovery, response.associated_devices().is_some()) {
            return false;
        }
        self.respond_to_source(source, seq, response, IeeeAddrRsp::NAME)
            .await;
        true
    }

    async fn handle_power_desc_req(&self, source: NetworkAddress, seq: u8, request: PowerDescReq) {
        let nwk_addr_of_interest = request.nwk_addr_of_interest();
        let power_descriptor = match descriptor_target(nwk_addr_of_interest) {
            DescriptorTarget::Local => Err(Status::NoDescriptor),
            DescriptorTarget::Remote(device) => Err(self.remote_descriptor_status(device).await),
            DescriptorTarget::Invalid => Err(Status::InvalidRequestType),
        };
        let Some(response) = PowerDescRsp::new(nwk_addr_of_interest, power_descriptor) else {
            error!("Failed to construct Power_Desc_rsp");
            return;
        };

        self.respond_to_source(source, seq, response, "Power_Desc_rsp")
            .await;
    }

    async fn handle_simple_desc_req(
        &self,
        source: NetworkAddress,
        seq: u8,
        request: SimpleDescReq,
    ) {
        let nwk_addr_of_interest = request.nwk_address_of_interest();
        let descriptor = match (request.endpoint(), descriptor_target(nwk_addr_of_interest)) {
            (Ok(Endpoint::Data | Endpoint::Broadcast), _) => Err(Status::InvalidEndpoint),
            (Err(_), DescriptorTarget::Local) => Err(Status::NotActive),
            (Ok(endpoint), DescriptorTarget::Local) => match self.ncp.get_endpoints().await {
                Ok(descriptors) => simple_descriptor(endpoint, &descriptors),
                Err(error) => {
                    error!("Failed to read local endpoints for Simple_Desc_req: {error}");
                    Err(Status::NoDescriptor)
                }
            },
            (_, DescriptorTarget::Remote(device)) => {
                Err(self.remote_descriptor_status(device).await)
            }
            (_, DescriptorTarget::Invalid) => Err(Status::InvalidRequestType),
        };
        let Some(response) = SimpleDescRsp::new(nwk_addr_of_interest, descriptor)
            .or_else(|| SimpleDescRsp::new(nwk_addr_of_interest, Err(Status::NoDescriptor)))
        else {
            return;
        };

        self.respond_to_source(source, seq, response, "Simple_Desc_rsp")
            .await;
    }

    async fn handle_active_ep_req(&self, source: NetworkAddress, seq: u8, request: ActiveEpReq) {
        let nwk_addr_of_interest = request.nwk_addr_of_interest();
        let endpoints = match descriptor_target(nwk_addr_of_interest) {
            DescriptorTarget::Local => match self.ncp.get_endpoints().await {
                Ok(descriptors) => active_endpoints(&descriptors),
                Err(error) => {
                    error!("Failed to read local endpoints for Active_EP_req: {error}");
                    Err(Status::NoDescriptor)
                }
            },
            DescriptorTarget::Remote(device) => Err(self.remote_descriptor_status(device).await),
            DescriptorTarget::Invalid => Err(Status::InvalidRequestType),
        };
        let response = ActiveEpRsp::new(nwk_addr_of_interest, endpoints);

        self.respond_to_source(source, seq, response, "Active_EP_rsp")
            .await;
    }

    async fn handle_system_server_discovery_req(
        &self,
        source: NetworkAddress,
        seq: u8,
        request: SystemServerDiscoveryReq,
    ) {
        let Some(server_mask) = matching_server_mask(request.server_mask(), &self.descriptor)
        else {
            return;
        };
        let response = SystemServerDiscoveryRsp::new(Status::Success.into(), server_mask.bits());

        self.respond_to_source(source, seq, response, "System_Server_Discovery_rsp")
            .await;
    }

    async fn remote_descriptor_status(&self, device: Device) -> Status {
        let device_is_known = self.ncp.short_id_to_ieee_address(device).await.is_ok();
        unavailable_child_status(device_is_known)
    }

    async fn respond_to_source<T>(
        &self,
        source: NetworkAddress,
        seq: u8,
        response: T,
        response_name: &str,
    ) where
        T: ClusterSpecific + ToLeStream,
    {
        let Ok(node_id) = source.as_u16().try_into().inspect_err(|error| {
            warn!("Invalid node ID: {error:?}");
        }) else {
            return;
        };

        if let Err(error) = self.respond(seq, node_id, response).await {
            error!("Failed to send {response_name}: {error:?}");
        }
    }

    async fn respond<T>(&self, seq: u8, device: Device, payload: T) -> Result<(), Error>
    where
        T: ClusterSpecific + ToLeStream,
    {
        if self.ncp.zdp_operation_revoked() {
            return Ok(());
        }
        let destination: RequestDestination = NetworkDestination::new(
            NetworkAddress::new(device.as_u16())
                .expect("device short addresses are valid APSDE network addresses"),
            IndividualEndpoint::new(Endpoint::Data).expect("ZDO endpoint is individual"),
        )
        .into();
        let request = crate::aps::data_request(
            destination,
            IndividualEndpoint::new(Endpoint::Data).expect("ZDO endpoint is individual"),
            Metadata::new(Profile::Network, T::ID),
            Frame::new(seq, payload).to_le_stream().collect(),
        );
        let transmission = self
            .aps
            .transmit_with_scope(request, self.ncp.zdp_operation_scope().cloned())
            .await?;
        track_reply_completion(transmission, self.inbox.clone());
        Ok(())
    }

    /// Process a Match Descriptor request and unicast any required response to its originator.
    async fn handle_match_desc_req(
        &self,
        source: NetworkAddress,
        request_was_broadcast: bool,
        seq: u8,
        match_desc_req: MatchDescReq,
    ) {
        let Some(response) = self
            .match_desc_response(&match_desc_req, request_was_broadcast)
            .await
        else {
            return;
        };

        let Ok(node_id) = source.as_u16().try_into().inspect_err(|error| {
            warn!("Invalid node ID: {error:?}");
        }) else {
            return;
        };

        if let Err(error) = self.respond(seq, node_id, response).await {
            error!("Failed to send Match_Desc_rsp: {error:?}");
        }
    }

    /// Select a Match Descriptor response; `None` means the request must remain unanswered.
    async fn match_desc_response(
        &self,
        match_desc_req: &MatchDescReq,
        request_was_broadcast: bool,
    ) -> Option<MatchDescRsp> {
        let Ok(logical_type) = self
            .descriptor
            .flags()
            .logical_type()
            .inspect_err(|value| warn!("Invalid logical device type: {value:#04X}"))
        else {
            return None;
        };

        let nwk_addr_of_interest = match_desc_req.nwk_addr_of_interest();

        let response =
            match match_desc_action(logical_type, nwk_addr_of_interest, request_was_broadcast) {
                MatchDescAction::MatchLocalDescriptors => {
                    let Ok(endpoints) = self.ncp.get_endpoints().await else {
                        return None;
                    };
                    let Some(matches) = matching_endpoints(match_desc_req, &endpoints) else {
                        error!("Too many endpoints matched Match_Desc_req");
                        return None;
                    };

                    local_match_response(nwk_addr_of_interest, matches, request_was_broadcast)?
                }
                MatchDescAction::MatchRemoteDevice(nwk_address) => {
                    if self
                        .ncp
                        .short_id_to_ieee_address(nwk_address)
                        .await
                        .is_err()
                    {
                        MatchDescRsp::new(nwk_addr_of_interest, Err(Status::DeviceNotFound))
                    } else if request_was_broadcast {
                        return None;
                    } else {
                        MatchDescRsp::new(nwk_addr_of_interest, Err(Status::NoDescriptor))
                    }
                }
                MatchDescAction::RespondWithError(status) => {
                    MatchDescRsp::new(nwk_addr_of_interest, Err(status))
                }
                MatchDescAction::Ignore => return None,
            };

        Some(response)
    }

    /// Respond to a Node Descriptor request with the descriptor or an appropriate status.
    async fn handle_node_desc_req(
        &self,
        source: NetworkAddress,
        seq: u8,
        node_desc_req: NodeDescReq,
    ) {
        let Ok(node_id) = source.as_u16().try_into().inspect_err(|error| {
            warn!("Invalid node ID: {error:?}");
        }) else {
            return;
        };

        let Ok(logical_type) = self
            .descriptor
            .flags()
            .logical_type()
            .inspect_err(|value| warn!("Invalid logical device type: {value:#04X}"))
        else {
            return;
        };

        let nwk_addr_of_interest = node_desc_req.nwk_addr();
        let node_descriptor = match node_desc_action(logical_type, nwk_addr_of_interest) {
            NodeDescAction::RespondWithLocalDescriptor => Ok(self.descriptor.clone()),
            NodeDescAction::ResolveChild(nwk_address) => {
                let child_is_known = self.ncp.short_id_to_ieee_address(nwk_address).await.is_ok();

                Err(unavailable_child_status(child_is_known))
            }
            NodeDescAction::RespondWithError(status) => Err(status),
        };
        let ieee_address = match self.ncp.get_ieee_address().await {
            Ok(address) => address,
            Err(error) => {
                error!("Failed to get the coordinator IEEE address for Node_Desc_rsp: {error}");
                return;
            }
        };
        let Some(payload) = response_tlvs(&self.descriptor, ieee_address)
            .and_then(|tlvs| NodeDescRsp::new(nwk_addr_of_interest, node_descriptor, tlvs))
        else {
            error!("Failed to construct the required Node_Desc_rsp TLVs");
            return;
        };

        if let Err(error) = self.respond(seq, node_id, payload).await {
            error!("Failed to send Node_Desc_rsp: {error:?}");
        }
    }

    /// Reject a remote management permit-joining request without changing local joining state.
    async fn handle_mgmt_permit_joining_req(
        &self,
        source: NetworkAddress,
        request_was_broadcast: bool,
        seq: u8,
    ) {
        let Some(payload) = permit_joining_response(request_was_broadcast) else {
            return;
        };

        let Ok(node_id) = source.as_u16().try_into().inspect_err(|error| {
            warn!("Invalid node ID: {error:?}");
        }) else {
            return;
        };

        if let Err(error) = self.respond(seq, node_id, payload).await {
            error!("Failed to send Mgmt_Permit_Joining_rsp: {error:?}");
        }
    }
}

/// Construction of requests for background server operations.
impl ServerRequest {
    /// Create a request from a received ZDP command and its routing metadata.
    pub(super) const fn new(
        source: NetworkAddress,
        request_was_broadcast: bool,
        sequence: u8,
        command: Command,
    ) -> Self {
        Self {
            source,
            request_was_broadcast,
            sequence,
            command,
        }
    }
}

/// Return whether a command is handled by the local ZDP server.
pub(super) const fn is_server_request(command: &Command) -> bool {
    matches!(
        command,
        Command::DeviceAndServiceDiscovery(
            DeviceAndServiceDiscovery::NwkAddrReq(_)
                | DeviceAndServiceDiscovery::IeeeAddrReq(_)
                | DeviceAndServiceDiscovery::PowerDescReq(_)
                | DeviceAndServiceDiscovery::SimpleDescReq(_)
                | DeviceAndServiceDiscovery::ActiveEpReq(_)
                | DeviceAndServiceDiscovery::MatchDescReq(_)
                | DeviceAndServiceDiscovery::NodeDescReq(_)
                | DeviceAndServiceDiscovery::SystemServerDiscoveryReq(_)
        ) | Command::NetworkManagement(
            NetworkManagement::MgmtPermitJoiningReq(_)
                | NetworkManagement::MgmtNwkBeaconSurveyReq(_)
                | NetworkManagement::MgmtNwkUpdateReq(_)
                | NetworkManagement::MgmtNwkEnhancedUpdateReq(_)
        )
    )
}

/// Await a deferred ZDP response transmission and report any failure through the actor inbox.
pub(super) fn track_reply_completion(
    transmission: TransmissionResponse,
    inbox: WeakSender<Message>,
) {
    spawn(async move {
        let Err(error) = transmission.await else {
            return;
        };
        if matches!(error, zb_hw::Error::ZdpOperationCancelled) {
            return;
        }
        let Some(inbox) = inbox.upgrade() else {
            error!("ZDP server response transmission failed after actor shutdown: {error}");
            return;
        };
        if let Err(send_error) = inbox.send(Message::ReplyTransmissionFailed { error }).await {
            let Message::ReplyTransmissionFailed { error } = send_error.0 else {
                unreachable!("the failed message remains a ZDP reply transmission failure");
            };
            log::error!("Failed to report ZDP server response transmission failure: {error}");
        }
    });
}

pub(super) const fn permit_joining_response(
    request_was_broadcast: bool,
) -> Option<MgmtPermitJoiningRsp> {
    if request_was_broadcast {
        None
    } else {
        Some(MgmtPermitJoiningRsp::new(Status::InvalidRequestType))
    }
}
