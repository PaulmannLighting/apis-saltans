use std::future::poll_fn;
use std::iter::once;
use std::num::NonZeroUsize;
use std::sync::Mutex;
use std::task::Poll;
use std::time::{Duration, Instant};

use bytes::Bytes;
use le_stream::ToLeStream;
use tokio::runtime::Runtime;
use tokio::sync::mpsc::{WeakSender, channel};
use tokio::sync::oneshot;
use tokio::sync::oneshot::{Receiver, Sender};
use tokio::time::timeout;
use zb_aps::apsde::{
    ConfirmStatus, DataConfirm, DataIndication, DataRequest, Destination, IndicationMetadata,
    IndicationStatus, IndividualEndpoint, NetworkAddress, NetworkDestination, ReceivedDestination,
    RequestDestination, Security, Source, Status as ApsStatus,
};
use zb_core::node::Descriptor;
use zb_core::short_id::{Broadcast, Device};
use zb_core::types::ChannelsField;
use zb_core::{ClusterSpecific, Endpoint, IeeeAddress, Profile};
use zb_hw::{
    AddressDiscovery, AddressDiscoveryCommand, AddressDiscoveryMode, AddressDiscoveryRequest,
    ApsdeEvent, AssociatedDevice, BasicNetworkUpdateMode, ChannelMask, DelegatedNetworkUpdates,
    Driver, EnhancedNetworkUpdateMode, Error as HardwareError, FoundNetwork, NetworkUpdateBands,
    NetworkUpdateCommand, NetworkUpdateOutcome, NetworkUpdateRejection, NetworkUpdateRequest,
    NetworkUpdateScan, Operation, ScanDuration, ScannedChannel, TransmissionError,
    ZdpOperationScope,
};
use zb_zdp::{
    ActiveEpReq, AppFlags, Clusters, Command, DeviceAndServiceDiscovery, Frame, NwkAddrReq,
    NwkAddrRsp, RequestType, SimpleDescriptor, Status,
};

use super::server::{permit_joining_response, track_reply_completion};
use super::{Message, Transceiver};
use crate::aps::{Aps, Message as ApsMessage, Metadata, TransmissionResponse};
use crate::event::EventSink;
use crate::zdp::ZdpKey;
use crate::{Error, ReceivedIndication, Zdp};

const NO_WORK_LIMIT: usize = 0;
const SEQUENCE_OFFSET: usize = 0;
const CHANNEL_SIZE: usize = 1;
const APS_COUNTER: u8 = 1;
const LINK_QUALITY: u8 = u8::MAX;
const LOCAL_ADDRESS: u16 = 0;
const REMOTE_ADDRESS: u16 = 1;
const SEQUENCE: u8 = 42;
const NCP_CHANNEL_SIZE: NonZeroUsize = NonZeroUsize::MIN;
const TEST_TIMEOUT: Duration = Duration::from_millis(100);
const COORDINATOR_IEEE: IeeeAddress = IeeeAddress::new(1, 2, 3, 4, 5, 6, 7, 8);
const TEST_CHILD_IEEE: IeeeAddress = IeeeAddress::new(0, 0, 0, 0, 0, 0, 0, 1);

#[derive(Debug, Default)]
struct DelayedEndpointDriver {
    started: Mutex<Option<Sender<()>>>,
    release: Mutex<Option<Receiver<()>>>,
    discovery: Option<AddressDiscovery>,
    update_release: Option<Receiver<()>>,
    network_update: Option<(
        std::sync::mpsc::Sender<NetworkUpdateRequest>,
        NetworkUpdateOutcome,
    )>,
    discovery_mode: AddressDiscoveryMode,
    basic_network_update_mode: BasicNetworkUpdateMode,
    enhanced_network_update_mode: EnhancedNetworkUpdateMode,
    network_update_bands: Option<NetworkUpdateBands>,
    registered_updates: Option<std::sync::mpsc::Sender<NetworkUpdateRequest>>,
    native_discovery: Option<std::sync::mpsc::Sender<AddressDiscoveryRequest>>,
    endpoints: Option<Box<[SimpleDescriptor]>>,
    transmissions: Option<tokio::sync::mpsc::Sender<(DataRequest<Bytes>, u8)>>,
}

impl Driver for DelayedEndpointDriver {
    fn address_discovery_mode(&self) -> AddressDiscoveryMode {
        self.discovery_mode
    }

    fn basic_network_update_mode(&self) -> BasicNetworkUpdateMode {
        self.basic_network_update_mode
    }

    fn enhanced_network_update_mode(&self) -> EnhancedNetworkUpdateMode {
        self.enhanced_network_update_mode
    }

    fn network_update_bands(&self) -> Option<NetworkUpdateBands> {
        self.network_update_bands
    }

    async fn handle_address_discovery(
        &mut self,
        request: AddressDiscoveryRequest,
    ) -> Result<(), HardwareError> {
        let sender = self
            .native_discovery
            .as_ref()
            .ok_or(HardwareError::Unsupported(
                Operation::HandleAddressDiscovery,
            ))?;
        sender.send(request).unwrap();
        Ok(())
    }

    async fn network_update(
        &mut self,
        request: NetworkUpdateRequest,
    ) -> Result<NetworkUpdateOutcome, HardwareError> {
        let (sender, outcome) = self
            .network_update
            .as_ref()
            .ok_or(HardwareError::Unsupported(Operation::NetworkUpdate))?;
        sender.send(request).unwrap();
        if let Some(release) = self.update_release.take() {
            release.await.unwrap();
        }
        Ok(outcome.clone())
    }

    async fn address_discovery(
        &mut self,
        destination: NetworkAddress,
    ) -> Result<AddressDiscovery, HardwareError> {
        assert_eq!(destination, network_address(REMOTE_ADDRESS));
        self.discovery
            .clone()
            .ok_or(HardwareError::Unsupported(Operation::AddressDiscovery))
    }

    async fn get_endpoints(&self) -> Result<Box<[SimpleDescriptor]>, HardwareError> {
        if let Some(endpoints) = &self.endpoints {
            return Ok(endpoints.clone());
        }
        self.started
            .lock()
            .expect("test driver start lock is available")
            .take()
            .expect("test driver receives one endpoint query")
            .send(())
            .expect("test waits for the endpoint query");
        let release = self
            .release
            .lock()
            .expect("test driver release lock is available")
            .take()
            .expect("test driver receives one endpoint query");
        release
            .await
            .expect("test controls endpoint query completion");
        Ok(Vec::new().into_boxed_slice())
    }

    async fn get_pan_id(&mut self) -> Result<u16, HardwareError> {
        unsupported(Operation::GetPanId)
    }

    async fn get_ieee_address(&mut self) -> Result<IeeeAddress, HardwareError> {
        unsupported(Operation::GetIeeeAddress)
    }

    async fn scan_networks(
        &mut self,
        _channel_mask: ChannelMask,
        _duration: ScanDuration,
    ) -> Result<Vec<FoundNetwork>, HardwareError> {
        unsupported(Operation::ScanNetworks)
    }

    async fn scan_channels(
        &mut self,
        _channel_mask: ChannelMask,
        _duration: ScanDuration,
    ) -> Result<Vec<ScannedChannel>, HardwareError> {
        unsupported(Operation::ScanChannels)
    }

    async fn allow_joins(&mut self, _duration: Duration) -> Result<Duration, HardwareError> {
        unsupported(Operation::AllowJoins)
    }

    async fn route_request(&mut self, _radius: u8) -> Result<(), HardwareError> {
        unsupported(Operation::RouteRequest)
    }

    async fn short_id_to_ieee_address(
        &mut self,
        _short_id: Device,
    ) -> Result<IeeeAddress, HardwareError> {
        unsupported(Operation::ShortIdToIeeeAddress)
    }

    async fn ieee_address_to_short_id(
        &mut self,
        _ieee_address: IeeeAddress,
    ) -> Result<Device, HardwareError> {
        unsupported(Operation::IeeeAddressToShortId)
    }

    async fn transmit(
        &mut self,
        request: DataRequest<Bytes>,
        counter: u8,
    ) -> Result<(), HardwareError> {
        let Some(transmissions) = &self.transmissions else {
            return unsupported(Operation::Transmit);
        };
        transmissions.send((request, counter)).await?;
        Ok(())
    }
}

impl DelegatedNetworkUpdates for DelayedEndpointDriver {
    async fn handle_network_update(
        &mut self,
        request: NetworkUpdateRequest,
    ) -> Result<NetworkUpdateOutcome, HardwareError> {
        self.registered_updates
            .as_ref()
            .unwrap()
            .send(request)
            .unwrap();
        Ok(NetworkUpdateOutcome::NoReply)
    }
}

#[test]
fn permit_joining_rejects_unicast_and_ignores_broadcast_requests() {
    let response = permit_joining_response(false).expect("a unicast request requires a rejection");

    assert_eq!(response.status(), Ok(Status::InvalidRequestType));
    assert!(permit_joining_response(true).is_none());
}

#[test]
fn coordinator_replies_to_unicast_beacon_survey_requests() {
    let configuration = &[SEQUENCE, 0, 5, 1, 0, 8, 0, 0, 1];
    let duplicate_pages = &[SEQUENCE, 0, 9, 2, 0, 8, 0, 0, 0, 16, 0, 0, 1];
    for (request, expected) in [
        (&[SEQUENCE][..], Status::MissingTlv),
        (&configuration[..], Status::NotPermitted),
    ] {
        assert_eq!(
            management_request_response(0x003c, request, false),
            Some((0x803c, vec![SEQUENCE, expected.into()])),
        );
    }
    assert_eq!(
        management_request_response(0x003c, duplicate_pages, false),
        None
    );
    assert_eq!(
        management_request_response(0x003c, configuration, true),
        None
    );
}

#[test]
fn coordinator_replies_to_invalid_unicast_network_updates() {
    for (cluster, request) in [
        (0x0038, &[SEQUENCE, 0, 0x18, 0, 0, 0xfe, 9][..]),
        (0x0038, &[SEQUENCE, 0, 8, 0, 0, 0x42]),
        (0x0038, &[SEQUENCE, 0, 8, 0, 0, 0, 2]),
        (0x0039, &[SEQUENCE, 1, 0, 8, 0, 0, 0, 2]),
        (
            0x0039,
            &[SEQUENCE, 2, 0, 8, 0, 0, 0, 16, 0, 0, 0xff, 0, 0, 0],
        ),
        (0x0039, &[SEQUENCE, 1, 0, 0x18, 0, 0, 0xfe, 9]),
        (0x0039, &[SEQUENCE, 2, 0, 8, 0, 0, 0, 8, 0, 8, 0, 1]),
    ] {
        assert_eq!(
            management_request_response(cluster, request, false),
            Some((
                cluster | 0x8000,
                vec![SEQUENCE, 0x80, 0, 0, 0, 0, 0, 0, 0, 0, 0]
            )),
        );
        assert_eq!(management_request_response(cluster, request, true), None);
    }
}

#[test]
fn coordinator_reports_ncp_energy_measurements_for_delegated_network_updates() {
    let channels = ChannelsField::SCAN_CHANNEL_11 | ChannelsField::SCAN_CHANNEL_12;
    assert!(NetworkUpdateScan::new(0, channels, 0, 0, Box::new([0])).is_none());
    for (cluster, request) in [
        (0x0038, &[SEQUENCE, 0, 0x18, 0, 0, 3, 1][..]),
        (0x0039, &[SEQUENCE, 1, 0, 0x18, 0, 0, 3, 1][..]),
    ] {
        let (sender, requests) = std::sync::mpsc::channel();
        let scan =
            NetworkUpdateScan::new(0, channels, 0x1234, 0x50, Box::new([0x18, 0x71])).unwrap();
        let driver = DelayedEndpointDriver {
            basic_network_update_mode: BasicNetworkUpdateMode::Delegated,
            network_update: Some((sender, NetworkUpdateOutcome::Scan(scan))),
            ..DelayedEndpointDriver::default()
        };
        assert_eq!(
            server_request_response(cluster, request, false, true, driver),
            Some((
                cluster | 0x8000,
                vec![
                    SEQUENCE, 0, 0, 0x18, 0, 0, 0x34, 0x12, 0x50, 0, 2, 0x18, 0x71
                ]
            ))
        );
        let update = requests.try_recv().unwrap();
        assert_eq!(update.source, network_address(REMOTE_ADDRESS));
        assert!(!update.broadcast);
        assert!(update.command.scan_duration().is_scan());
    }
}

#[test]
fn coordinator_applies_delegated_network_changes_and_routes_rejections() {
    let attributes = &[SEQUENCE, 0, 8, 0, 0, 0xff, 9, 0, 0];
    let (sender, requests) = std::sync::mpsc::channel();
    let driver = DelayedEndpointDriver {
        network_update: Some((sender, NetworkUpdateOutcome::NoReply)),
        ..DelayedEndpointDriver::default()
    };
    assert_eq!(
        server_request_response(0x0038, attributes, true, true, driver),
        None
    );
    let NetworkUpdateCommand::Basic(update) = requests.try_recv().unwrap().command else {
        panic!("expected a basic update");
    };
    assert_eq!(update.scan_duration().discriminant(), 0xff);

    let change = &[SEQUENCE, 0, 8, 0, 0, 0xfe, 9];
    for broadcast in [false, true] {
        let (sender, requests) = std::sync::mpsc::channel();
        let driver = DelayedEndpointDriver {
            network_update: Some((sender, NetworkUpdateOutcome::NoReply)),
            ..DelayedEndpointDriver::default()
        };
        assert_eq!(
            server_request_response(0x0038, change, broadcast, true, driver),
            None
        );
        let update = requests.try_recv().unwrap();
        assert_eq!(update.broadcast, broadcast);
        let NetworkUpdateCommand::Basic(update) = update.command else {
            panic!("expected a basic update");
        };
        assert_eq!(update.scan_channels(), 1 << 11);
        assert_eq!(update.scan_duration().discriminant(), 0xfe);

        for reason in [
            NetworkUpdateRejection::UnsupportedChannel,
            NetworkUpdateRejection::UnauthorizedChannelChange,
        ] {
            let (sender, requests) = std::sync::mpsc::channel();
            let driver = DelayedEndpointDriver {
                network_update: Some((sender, NetworkUpdateOutcome::Rejected(reason))),
                ..DelayedEndpointDriver::default()
            };
            assert_eq!(
                server_request_response(0x0038, change, broadcast, true, driver),
                (!broadcast).then_some((
                    0x8038,
                    vec![SEQUENCE, reason.status().into(), 0, 0, 0, 0, 0, 0, 0, 0, 0]
                )),
            );
            assert!(requests.try_recv().is_ok());
        }
    }
}

#[test]
fn coordinator_does_not_run_broadcast_scans_or_firmware_owned_network_updates() {
    let (sender, requests) = std::sync::mpsc::channel();
    let driver = || DelayedEndpointDriver {
        network_update: Some((sender.clone(), NetworkUpdateOutcome::NoReply)),
        ..DelayedEndpointDriver::default()
    };
    let scan = &[SEQUENCE, 0, 8, 0, 0, 3, 1];
    assert_eq!(
        server_request_response(0x0038, scan, true, true, driver()),
        None
    );
    assert_eq!(
        server_request_response(0x0038, scan, false, false, driver()),
        None
    );
    assert!(requests.try_recv().is_err());
    assert_eq!(management_request_response(0x0038, scan, false), None);
    assert_eq!(
        management_request_response(0x0039, &[SEQUENCE, 1, 0, 8, 0, 0, 3, 1], false),
        Some((
            0x8039,
            vec![
                SEQUENCE,
                Status::NotSupported.into(),
                0,
                0,
                0,
                0,
                0,
                0,
                0,
                0,
                0
            ]
        ))
    );
}

#[test]
fn absent_enhanced_server_takes_precedence_over_invalid_parameters() {
    let driver = || DelayedEndpointDriver {
        enhanced_network_update_mode: EnhancedNetworkUpdateMode::Unavailable,
        ..DelayedEndpointDriver::default()
    };
    let request = &[SEQUENCE, 1, 0, 8, 0, 0, 0, 2];
    assert_eq!(
        server_request_response(0x0039, request, false, true, driver()),
        Some((
            0x8039,
            vec![
                SEQUENCE,
                Status::NotSupported.into(),
                0,
                0,
                0,
                0,
                0,
                0,
                0,
                0,
                0
            ],
        ))
    );
    assert_eq!(
        server_request_response(0x0039, request, true, true, driver()),
        None
    );
}

#[test]
fn missing_delegated_basic_network_update_records_a_runtime_diagnostic() {
    Runtime::new().unwrap().block_on(async {
        for basic_network_update_mode in [
            BasicNetworkUpdateMode::Firmware,
            BasicNetworkUpdateMode::Delegated,
        ] {
            let (ncp, driver) = DelayedEndpointDriver {
                basic_network_update_mode,
                ..DelayedEndpointDriver::default()
            }
            .into_actor(NCP_CHANNEL_SIZE);
            let _driver = tokio::spawn(driver);
            let (aps, mut aps_messages) = channel(CHANNEL_SIZE);
            let (inbox, mut messages) = channel(CHANNEL_SIZE);
            let (events, mut event_receiver) = channel(CHANNEL_SIZE);
            let sink = EventSink::new(events);
            let runtime = crate::CoordinatorRuntime::new(sink.clone());
            assert_eq!(
                runtime.zdp_diagnostics().unsupported_basic_network_updates,
                0
            );
            let mut actor = Transceiver::new(
                ncp,
                Aps::new(aps),
                sink,
                Descriptor::default(),
                inbox.downgrade(),
            );
            let frame = Frame::<Command>::parse_with_cluster_id(
                0x0038,
                [SEQUENCE, 0, 8, 0, 0, 3, 1].into_iter(),
            )
            .unwrap()
            .unwrap();
            actor.handle_message_received(
                received_request(frame, false),
                true,
                Some(ZdpOperationScope::default()),
            );
            assert!(matches!(
                timeout(TEST_TIMEOUT, messages.recv()).await.unwrap(),
                Some(Message::ServerOperationFinished { .. })
            ));
            assert_eq!(
                runtime.zdp_diagnostics().unsupported_basic_network_updates,
                1
            );
            assert!(event_receiver.try_recv().is_err());
            assert!(aps_messages.try_recv().is_err());
            runtime.shutdown().await;
        }
    });
}

fn management_request_response(
    cluster: u16,
    bytes: &[u8],
    broadcast: bool,
) -> Option<(u16, Vec<u8>)> {
    server_request_response(
        cluster,
        bytes,
        broadcast,
        true,
        DelayedEndpointDriver::default(),
    )
}

fn server_request_response(
    cluster: u16,
    bytes: &[u8],
    broadcast: bool,
    response_required: bool,
    driver: DelayedEndpointDriver,
) -> Option<(u16, Vec<u8>)> {
    Runtime::new().unwrap().block_on(async {
        let frame = Frame::<Command>::parse_with_cluster_id(cluster, bytes.iter().copied())
            .unwrap()
            .expect("structurally valid request");
        let (ncp, driver) = driver.into_actor(NCP_CHANNEL_SIZE);
        let _driver = tokio::spawn(driver);
        let (aps, mut aps_messages) = channel(CHANNEL_SIZE);
        let (inbox, mut messages) = channel(CHANNEL_SIZE);
        let (events, _events) = channel(CHANNEL_SIZE);
        let mut actor = Transceiver::new(
            ncp,
            Aps::new(aps),
            EventSink::new(events),
            Descriptor::default(),
            inbox.downgrade(),
        );
        let scope = ZdpOperationScope::default();
        actor.handle_message_received(
            received_request(frame, broadcast),
            response_required,
            Some(scope.clone()),
        );
        if !response_required {
            assert!(actor.server_operations.is_empty());
            assert!(aps_messages.try_recv().is_err());
            assert!(messages.try_recv().is_err());
            return None;
        }

        let message = timeout(
            TEST_TIMEOUT,
            poll_fn(|context| {
                if let Poll::Ready(message) = aps_messages.poll_recv(context) {
                    return Poll::Ready(message);
                }
                messages.poll_recv(context).map(|message| {
                    assert!(matches!(
                        message,
                        Some(Message::ServerOperationFinished { .. })
                    ));
                    None
                })
            }),
        )
        .await
        .expect("management server operation completes");
        message.map(|message| {
            let ApsMessage::Transmit {
                request,
                scope: reply_scope,
                admission: None,
                response,
            } = message
            else {
                panic!("expected APS transmit");
            };
            scope.revoke();
            assert!(reply_scope.unwrap().is_revoked());
            response.send(Err(Error::SendError)).unwrap();
            (request.cluster_id(), request.asdu().to_vec())
        })
    })
}

#[test]
fn extended_address_replies_page_the_end_device_table_with_the_aps_budget() {
    for (cluster, query) in [
        (0x0000, TEST_CHILD_IEEE.to_le_stream().collect::<Vec<_>>()),
        (0x0001, 0x1234_u16.to_le_bytes().to_vec()),
    ] {
        let header: Vec<_> = [SEQUENCE, 0]
            .into_iter()
            .chain(COORDINATOR_IEEE.to_le_stream())
            .chain(LOCAL_ADDRESS.to_le_bytes())
            .collect();
        for (start, budget, suffix) in [
            (0, 16, &[1, 0, 0x34, 0x12][..]),
            (1, 19, &[2, 1, 0x78, 0x56, 0xba, 0x09]),
            (2, 16, &[1, 2, 0xba, 0x09]),
            (3, 16, &[0]),
            (0, 15, &[0]),
        ] {
            let request: Vec<_> = [SEQUENCE]
                .into_iter()
                .chain(query.iter().copied())
                .chain([1, start])
                .collect();
            let mut expected = header.clone();
            expected.extend_from_slice(suffix);
            assert_eq!(
                server_request_response(
                    cluster,
                    &request,
                    false,
                    true,
                    address_discovery_driver(budget)
                ),
                Some((cluster | 0x8000, expected)),
            );
        }
        let request: Vec<_> = [SEQUENCE].into_iter().chain(query).chain([1, 0]).collect();
        assert_eq!(
            server_request_response(
                cluster,
                &request,
                false,
                false,
                address_discovery_driver(16)
            ),
            None
        );
    }
}

#[test]
fn delegated_address_requests_use_a_snapshot_with_the_default_ownership_mode() {
    for (cluster, query) in [
        (
            NwkAddrReq::ID,
            TEST_CHILD_IEEE.to_le_stream().collect::<Vec<_>>(),
        ),
        (0x0001, 0x1234_u16.to_le_bytes().to_vec()),
    ] {
        for (request_type, ieee, address, page) in [
            (0, TEST_CHILD_IEEE, 0x1234_u16, &[][..]),
            (1, COORDINATOR_IEEE, LOCAL_ADDRESS, &[1, 0, 0x34, 0x12][..]),
        ] {
            let bytes = once(SEQUENCE)
                .chain(query.iter().copied())
                .chain([request_type, 0])
                .collect::<Vec<_>>();
            let expected = [SEQUENCE, 0]
                .into_iter()
                .chain(ieee.to_le_stream())
                .chain(address.to_le_bytes())
                .chain(page.iter().copied())
                .collect();
            let (sender, native) = std::sync::mpsc::channel();
            let driver = DelayedEndpointDriver {
                discovery_mode: AddressDiscoveryMode::default(),
                native_discovery: Some(sender),
                ..address_discovery_driver(16)
            };
            assert_eq!(
                server_request_response(cluster, &bytes, false, true, driver),
                Some((cluster | 0x8000, expected)),
            );
            assert!(native.try_recv().is_err());
        }
    }
}

#[test]
fn address_discovery_uses_the_required_failure_status_and_addresses() {
    let unknown = IeeeAddress::new(0, 0, 0, 0, 0, 0, 0, 9);
    let nwk_request: Vec<_> = [SEQUENCE]
        .into_iter()
        .chain(unknown.to_le_stream())
        .chain([1, 0])
        .collect();
    let nwk_failure: Vec<_> = [SEQUENCE, 0x81]
        .into_iter()
        .chain(unknown.to_le_stream())
        .chain([0xff, 0xff])
        .collect();
    assert_eq!(
        server_request_response(0, &nwk_request, false, true, address_discovery_driver(16)),
        Some((0x8000, nwk_failure))
    );
    assert_eq!(
        server_request_response(0, &nwk_request, true, true, address_discovery_driver(16)),
        None
    );

    let reserved_nwk: Vec<_> = [SEQUENCE]
        .into_iter()
        .chain(TEST_CHILD_IEEE.to_le_stream())
        .chain([2, 0])
        .collect();
    assert_eq!(
        server_request_response(0, &reserved_nwk, true, true, address_discovery_driver(16)),
        None
    );
    let ieee_failure: Vec<_> = [SEQUENCE, 0x80]
        .into_iter()
        .chain(COORDINATOR_IEEE.to_le_stream())
        .chain(LOCAL_ADDRESS.to_le_bytes())
        .collect();
    assert_eq!(
        server_request_response(
            1,
            &[SEQUENCE, 0x34, 0x12, 2, 0],
            false,
            true,
            address_discovery_driver(16)
        ),
        Some((0x8001, ieee_failure)),
    );
}

#[test]
fn fixed_address_replies_fit_a_twelve_byte_asdu_budget() {
    let unknown = IeeeAddress::new(0, 0, 0, 0, 0, 0, 0, 9);
    for (cluster, query, request_type, status, response_ieee, response_nwk) in [
        (
            0,
            TEST_CHILD_IEEE.to_le_stream().collect::<Vec<_>>(),
            0,
            0,
            TEST_CHILD_IEEE,
            0x1234_u16,
        ),
        (
            1,
            0x1234_u16.to_le_bytes().to_vec(),
            0,
            0,
            TEST_CHILD_IEEE,
            0x1234_u16,
        ),
        (
            0,
            unknown.to_le_stream().collect(),
            1,
            0x81,
            unknown,
            u16::MAX,
        ),
        (
            1,
            0xabcd_u16.to_le_bytes().to_vec(),
            1,
            0x81,
            zb_zdp::AddressResponseFailure::UNKNOWN_IEEE_ADDRESS,
            0xabcd,
        ),
    ] {
        let bytes = once(SEQUENCE)
            .chain(query)
            .chain([request_type, 0])
            .collect::<Vec<_>>();
        let expected = [SEQUENCE, status]
            .into_iter()
            .chain(response_ieee.to_le_stream())
            .chain(response_nwk.to_le_bytes())
            .collect::<Vec<_>>();
        assert_eq!(expected.len(), 12);
        assert_eq!(
            server_request_response(cluster, &bytes, false, true, address_discovery_driver(12)),
            Some((cluster | 0x8000, expected))
        );

        let (sender, native) = std::sync::mpsc::channel();
        let driver = DelayedEndpointDriver {
            native_discovery: Some(sender),
            ..address_discovery_driver(11)
        };
        assert_eq!(
            server_request_response(cluster, &bytes, false, true, driver),
            None
        );
        assert!(native.try_recv().is_ok());
        assert!(native.try_recv().is_err());
    }
}

#[test]
fn a_broadcast_network_address_miss_does_not_need_a_reply_budget() {
    let bytes = once(SEQUENCE)
        .chain(IeeeAddress::new(0, 0, 0, 0, 0, 0, 0, 9).to_le_stream())
        .chain([1, 0])
        .collect::<Vec<_>>();
    let (sender, native) = std::sync::mpsc::channel();
    let driver = DelayedEndpointDriver {
        native_discovery: Some(sender),
        ..address_discovery_driver(1)
    };
    assert_eq!(
        server_request_response(NwkAddrReq::ID, &bytes, true, true, driver),
        None
    );
    assert!(native.try_recv().is_err());
}

#[test]
fn delegated_address_requests_use_explicit_native_fallback_once() {
    let nwk: Vec<_> = [SEQUENCE]
        .into_iter()
        .chain(TEST_CHILD_IEEE.to_le_stream())
        .chain([1, 3])
        .collect();
    for (cluster, bytes, broadcast) in [
        (0x0000, nwk.as_slice(), true),
        (0x0001, &[SEQUENCE, 0x34, 0x12, 1, 3][..], false),
    ] {
        for (discovery_mode, budget) in [
            (AddressDiscoveryMode::Firmware, None),
            (AddressDiscoveryMode::Host, None),
            (AddressDiscoveryMode::Host, Some(12)),
        ] {
            let (sender, native) = std::sync::mpsc::channel();
            let driver = DelayedEndpointDriver {
                discovery_mode,
                native_discovery: Some(sender),
                ..budget.map_or_else(DelayedEndpointDriver::default, address_discovery_driver)
            };
            assert_eq!(
                server_request_response(cluster, bytes, broadcast, true, driver),
                None
            );
            let request = native.try_recv().unwrap();
            assert_eq!(request.source, network_address(REMOTE_ADDRESS));
            assert_eq!(request.broadcast, broadcast);
            assert_eq!(request.sequence, SEQUENCE);
            match request.command {
                AddressDiscoveryCommand::Network(request) => {
                    assert_eq!(cluster, 0);
                    assert_eq!(request.to_le_stream().collect::<Vec<_>>(), bytes[1..]);
                }
                AddressDiscoveryCommand::Ieee(request) => {
                    assert_eq!(cluster, 1);
                    assert_eq!(request.to_le_stream().collect::<Vec<_>>(), bytes[1..]);
                }
            }
            assert!(native.try_recv().is_err());
        }
        let driver = DelayedEndpointDriver {
            discovery_mode: AddressDiscoveryMode::Host,
            ..DelayedEndpointDriver::default()
        };
        assert_eq!(
            server_request_response(cluster, bytes, broadcast, true, driver),
            None
        );

        let (sender, native) = std::sync::mpsc::channel();
        let driver = DelayedEndpointDriver {
            native_discovery: Some(sender),
            ..DelayedEndpointDriver::default()
        };
        assert_eq!(
            server_request_response(cluster, bytes, broadcast, false, driver),
            None
        );
        assert!(native.try_recv().is_err());
    }
}

#[test]
fn an_authoritative_empty_neighbor_table_returns_a_zero_count_for_the_local_device() {
    let nwk_request: Vec<_> = [SEQUENCE]
        .into_iter()
        .chain(COORDINATOR_IEEE.to_le_stream())
        .chain([1, 0])
        .collect();
    let expected: Vec<_> = [SEQUENCE, 0]
        .into_iter()
        .chain(COORDINATOR_IEEE.to_le_stream())
        .chain([0, 0, 0])
        .collect();
    for (cluster, bytes) in [
        (0x0000, nwk_request.as_slice()),
        (0x0001, &[SEQUENCE, 0, 0, 1, 0]),
    ] {
        let mut driver = address_discovery_driver(13);
        driver.discovery.as_mut().unwrap().associated_devices = Box::new([]);
        let (sender, native) = std::sync::mpsc::channel();
        driver.native_discovery = Some(sender);
        assert_eq!(
            server_request_response(cluster, bytes, false, true, driver),
            Some((cluster | 0x8000, expected.clone()))
        );
        assert!(native.try_recv().is_err());
    }
}

#[test]
fn queued_zdp_work_observes_scope_revocation_and_the_closed_caller() {
    Runtime::new().unwrap().block_on(async {
        for revoke_scope in [false, true] {
            let (native_sender, native) = std::sync::mpsc::channel();
            let (update_sender, updates) = std::sync::mpsc::channel();
            let driver = DelayedEndpointDriver {
                native_discovery: Some(native_sender),
                network_update: Some((update_sender, NetworkUpdateOutcome::NoReply)),
                ..DelayedEndpointDriver::default()
            };
            let (ncp, driver) = driver.into_actor(NonZeroUsize::new(2).unwrap());
            let scope = ZdpOperationScope::default();
            let scoped = ncp.clone().with_zdp_operation_scope(scope.clone());
            let handle = if revoke_scope { &scoped } else { &ncp };
            let mut address =
                Box::pin(handle.handle_address_discovery(delegated_address_request()));
            let mut update = Box::pin(handle.network_update(delegated_network_update()));

            // Poll both callers while the driver is idle to enqueue them deterministically.
            assert!(
                poll_fn(|context| Poll::Ready(address.as_mut().poll(context)))
                    .await
                    .is_pending()
            );
            assert!(
                poll_fn(|context| Poll::Ready(update.as_mut().poll(context)))
                    .await
                    .is_pending()
            );

            if revoke_scope {
                scope.revoke();
                tokio::spawn(driver);
                assert!(matches!(
                    address.await,
                    Err(HardwareError::ZdpOperationCancelled)
                ));
                assert!(matches!(
                    update.await,
                    Err(HardwareError::ZdpOperationCancelled)
                ));
            } else {
                drop((address, update));
                tokio::spawn(driver);
            }

            let next = ncp.with_zdp_operation_scope(ZdpOperationScope::default());
            next.handle_address_discovery(delegated_address_request())
                .await
                .unwrap();
            next.network_update(delegated_network_update())
                .await
                .unwrap();
            assert_eq!(native.try_iter().count(), 1);
            assert_eq!(updates.try_iter().count(), 1);
        }
    });
}

#[test]
fn admitted_network_update_finishes_after_revocation_and_discards_its_outcome() {
    Runtime::new().unwrap().block_on(async {
        let (update_sender, updates) = std::sync::mpsc::channel();
        let (release, wait) = oneshot::channel();
        let driver = DelayedEndpointDriver {
            network_update: Some((update_sender, NetworkUpdateOutcome::NoReply)),
            update_release: Some(wait),
            ..DelayedEndpointDriver::default()
        };
        let (ncp, driver) = driver.into_actor(NCP_CHANNEL_SIZE);
        let mut driver = Box::pin(driver);
        let scope = ZdpOperationScope::default();
        let scoped = ncp.clone().with_zdp_operation_scope(scope.clone());
        let mut update = Box::pin(scoped.network_update(delegated_network_update()));
        assert!(
            poll_fn(|context| Poll::Ready(update.as_mut().poll(context)))
                .await
                .is_pending()
        );
        assert!(
            poll_fn(|context| Poll::Ready(driver.as_mut().poll(context)))
                .await
                .is_pending()
        );
        assert_eq!(updates.try_recv().unwrap(), delegated_network_update());

        scope.revoke();
        release
            .send(())
            .expect("the admitted driver future is still running");
        tokio::spawn(driver);
        assert!(matches!(
            update.await,
            Err(HardwareError::ZdpOperationCancelled)
        ));
        assert!(updates.try_recv().is_err());
        assert_eq!(
            ncp.network_update(delegated_network_update())
                .await
                .unwrap(),
            NetworkUpdateOutcome::NoReply
        );
        assert_eq!(updates.try_recv().unwrap(), delegated_network_update());
    });
}

fn delegated_address_request() -> AddressDiscoveryRequest {
    AddressDiscoveryRequest {
        source: network_address(REMOTE_ADDRESS),
        broadcast: false,
        sequence: SEQUENCE,
        command: AddressDiscoveryCommand::Network(NwkAddrReq::new(
            TEST_CHILD_IEEE,
            RequestType::ExtendedResponse,
            0,
        )),
    }
}

fn delegated_network_update() -> NetworkUpdateRequest {
    NetworkUpdateRequest {
        source: network_address(REMOTE_ADDRESS),
        broadcast: true,
        command: NetworkUpdateCommand::Basic(Box::new(
            zb_zdp::MgmtNwkUpdateReq::new(
                ChannelsField::SCAN_CHANNEL_11.bits(),
                zb_zdp::ScanDuration::ChannelChange { nwk_update_id: 1 },
            )
            .unwrap(),
        )),
    }
}

#[test]
fn coordinator_setup_rejects_a_driver_without_address_reply_ownership() {
    let driver = DelayedEndpointDriver {
        discovery_mode: AddressDiscoveryMode::Unavailable,
        ..DelayedEndpointDriver::default()
    };
    let (ncp, _driver) = driver.into_actor(NCP_CHANNEL_SIZE);
    let (_hardware, input) = channel::<zb_hw::Event>(CHANNEL_SIZE);
    let (output, _events) = channel(CHANNEL_SIZE);
    assert!(matches!(
        crate::Coordinator::start(ncp, Descriptor::default(), input, output),
        Err(HardwareError::Unsupported(Operation::AddressDiscovery))
    ));
}

#[test]
fn coordinator_requires_network_update_servers_for_the_operating_bands() {
    Runtime::new().unwrap().block_on(async {
        for (basic, enhanced, bands, expected_error) in [
            (
                BasicNetworkUpdateMode::Unavailable,
                EnhancedNetworkUpdateMode::Unknown,
                None,
                Some(Operation::BasicNetworkUpdate),
            ),
            (
                BasicNetworkUpdateMode::Delegated,
                EnhancedNetworkUpdateMode::Unknown,
                Some(NetworkUpdateBands::Ghz2_4),
                Some(Operation::BasicNetworkUpdate),
            ),
            (
                BasicNetworkUpdateMode::SubGhzOnly,
                EnhancedNetworkUpdateMode::Unknown,
                None,
                Some(Operation::EnhancedNetworkUpdate),
            ),
            (
                BasicNetworkUpdateMode::Firmware,
                EnhancedNetworkUpdateMode::Unavailable,
                Some(NetworkUpdateBands::Both),
                Some(Operation::EnhancedNetworkUpdate),
            ),
            (
                BasicNetworkUpdateMode::SubGhzOnly,
                EnhancedNetworkUpdateMode::Delegated,
                None,
                Some(Operation::EnhancedNetworkUpdate),
            ),
            (
                BasicNetworkUpdateMode::SubGhzOnly,
                EnhancedNetworkUpdateMode::Firmware,
                None,
                None,
            ),
        ] {
            let driver = DelayedEndpointDriver {
                basic_network_update_mode: basic,
                enhanced_network_update_mode: enhanced,
                network_update_bands: bands,
                ..DelayedEndpointDriver::default()
            };
            let (ncp, _driver) = driver.into_actor(NCP_CHANNEL_SIZE);
            let (_hardware, input) = channel::<zb_hw::Event>(CHANNEL_SIZE);
            let (output, _events) = channel(CHANNEL_SIZE);
            let coordinator = crate::Coordinator::start_managed(
                ncp,
                Descriptor::default(),
                input,
                output,
                crate::CoordinatorConfig::default(),
            );
            if let Some(expected) = expected_error {
                assert!(matches!(
                    coordinator,
                    Err(HardwareError::Unsupported(actual)) if actual == expected
                ));
            } else {
                assert!(coordinator.is_ok());
            }
        }
    });
}

#[test]
fn registered_network_update_handler_serves_a_declared_dual_band_backend() {
    Runtime::new().unwrap().block_on(async {
        let (sent, received) = std::sync::mpsc::channel();
        let (ncp, driver) = DelayedEndpointDriver {
            basic_network_update_mode: BasicNetworkUpdateMode::Delegated,
            enhanced_network_update_mode: EnhancedNetworkUpdateMode::Delegated,
            network_update_bands: Some(NetworkUpdateBands::Both),
            registered_updates: Some(sent),
            ..DelayedEndpointDriver::default()
        }
        .actor_builder(NCP_CHANNEL_SIZE)
        .with_delegated_network_updates()
        .build();
        let _driver = tokio::spawn(driver);
        let (_hardware, input) = channel::<zb_hw::Event>(CHANNEL_SIZE);
        let (output, _events) = channel(CHANNEL_SIZE);
        let (_coordinator, runtime) = crate::Coordinator::start_managed(
            ncp.clone(),
            Descriptor::default(),
            input,
            output,
            crate::CoordinatorConfig::default(),
        )
        .unwrap();
        let request = delegated_network_update();
        assert_eq!(
            ncp.network_update(request.clone()).await.unwrap(),
            NetworkUpdateOutcome::NoReply
        );
        assert_eq!(received.try_recv().unwrap(), request);
        runtime.shutdown().await;
    });
}

fn address_discovery_driver(max_asdu_length: usize) -> DelayedEndpointDriver {
    let associated_devices = [0x1234, 0x5678, 0x09ba]
        .into_iter()
        .enumerate()
        .map(|(index, short)| AssociatedDevice {
            short_id: Device::new(short).unwrap(),
            ieee_address: IeeeAddress::new(0, 0, 0, 0, 0, 0, 0, u8::try_from(index + 1).unwrap()),
        })
        .collect();
    DelayedEndpointDriver {
        discovery_mode: AddressDiscoveryMode::Host,
        discovery: Some(AddressDiscovery {
            local_ieee_address: COORDINATOR_IEEE,
            associated_devices,
            max_asdu_length: NonZeroUsize::new(max_asdu_length).unwrap(),
        }),
        ..DelayedEndpointDriver::default()
    }
}

#[test]
fn oversized_local_simple_descriptor_returns_no_descriptor() {
    let endpoint = Endpoint::default();
    let descriptor = SimpleDescriptor::new(
        endpoint,
        Profile::ZigbeeHomeAutomation,
        0,
        AppFlags::empty(),
        Clusters::from_slice(&[0x0006; 29]).unwrap(),
        Clusters::new(),
    );
    let driver = DelayedEndpointDriver {
        endpoints: Some(Box::new([descriptor])),
        ..DelayedEndpointDriver::default()
    };
    assert_eq!(
        server_request_response(
            0x0004,
            &[SEQUENCE, 0, 0, endpoint.as_u8()],
            false,
            true,
            driver
        ),
        Some((0x8004, vec![SEQUENCE, Status::NoDescriptor.into(), 0, 0, 0])),
    );
}

#[test]
fn coordinator_reports_sorted_active_endpoints_and_distinguishes_invalid_from_inactive() {
    let driver = || {
        let endpoints = [
            Endpoint::GreenPower,
            Endpoint::try_from(3).unwrap(),
            Endpoint::default(),
            Endpoint::GreenPower,
        ]
        .into_iter()
        .map(|endpoint| {
            SimpleDescriptor::new(
                endpoint,
                Profile::ZigbeeHomeAutomation,
                0,
                AppFlags::empty(),
                Clusters::new(),
                Clusters::new(),
            )
        })
        .collect();
        DelayedEndpointDriver {
            endpoints: Some(endpoints),
            ..DelayedEndpointDriver::default()
        }
    };
    assert_eq!(
        server_request_response(0x0005, &[SEQUENCE, 0, 0], false, true, driver()),
        Some((0x8005, vec![SEQUENCE, 0, 0, 0, 3, 1, 3, 0xf2])),
    );
    for (target, endpoint, status) in [
        (0, 0, Status::InvalidEndpoint),
        (0, 0xff, Status::InvalidEndpoint),
        (1, 0xff, Status::InvalidEndpoint),
        (0, 2, Status::NotActive),
        (0, 0xf1, Status::NotActive),
    ] {
        assert_eq!(
            server_request_response(
                0x0004,
                &[SEQUENCE, target, 0, endpoint],
                false,
                true,
                driver()
            ),
            Some((0x8004, vec![SEQUENCE, status.into(), target, 0, 0])),
        );
    }
}

#[test]
fn coordinator_correlates_address_reply_before_decoding_its_device_page() {
    Runtime::new().unwrap().block_on(async {
        let (transmissions, mut wire) = channel(CHANNEL_SIZE);
        let (ncp, driver) = DelayedEndpointDriver {
            transmissions: Some(transmissions),
            ..DelayedEndpointDriver::default()
        }
        .into_actor(NCP_CHANNEL_SIZE);
        let _driver = tokio::spawn(driver);
        let (hardware, hardware_input) = channel::<zb_hw::Event>(CHANNEL_SIZE);
        let (output, _events) = channel(CHANNEL_SIZE);
        let coordinator = crate::Coordinator::start_with_config(
            ncp,
            Descriptor::default(),
            hardware_input,
            output,
            crate::CoordinatorConfig {
                inbox_capacity: NonZeroUsize::new(8).unwrap(),
                ..crate::CoordinatorConfig::default()
            },
        )
        .unwrap();
        let device = Device::new(REMOTE_ADDRESS).unwrap();
        let request = NwkAddrReq::new(TEST_CHILD_IEEE, RequestType::ExtendedResponse, 1);
        let response = coordinator.communicate(device, request).await.unwrap();

        let (transmitted, counter) = timeout(TEST_TIMEOUT, wire.recv()).await.unwrap().unwrap();
        let sequence = transmitted.asdu()[SEQUENCE_OFFSET];
        let confirmation = DataConfirm::new(
            Destination::Network {
                address: network_address(REMOTE_ADDRESS),
                endpoint: Endpoint::Data,
            },
            data_endpoint(),
            ConfirmStatus::success(),
            (),
        );
        hardware
            .send(zb_hw::Event::Apsde(ApsdeEvent::DataConfirm {
                counter,
                confirmation,
            }))
            .await
            .unwrap();

        let metadata = IndicationMetadata {
            destination: ReceivedDestination::Network {
                address: network_address(LOCAL_ADDRESS),
                endpoint: data_endpoint(),
            },
            source: Source::Network {
                address: network_address(REMOTE_ADDRESS),
                endpoint: data_endpoint(),
            },
            profile_id: Profile::Network.as_u16(),
            cluster_id: NwkAddrRsp::ID,
            status: IndicationStatus::success(),
            security: Security::<()>::Unsecured,
            link_quality: LINK_QUALITY,
            rx_time: (),
        };
        for (seq, broadcast, page) in [
            (sequence, false, &[][..]),
            (sequence, false, &[1, 0, 0x11, 0x11]),
            (sequence.wrapping_add(1), false, &[1, 1, 0x22, 0x22]),
            (sequence, true, &[1, 1, 0x33, 0x33]),
            (sequence, false, &[1, 1, 0x78, 0x56]),
        ] {
            let mut metadata = metadata.clone();
            if broadcast {
                metadata.destination = ReceivedDestination::Broadcast {
                    address: Broadcast::RxOnWhenIdle,
                    endpoint: Endpoint::Data,
                };
            }
            let bytes = [seq, 0]
                .into_iter()
                .chain(COORDINATOR_IEEE.to_le_stream())
                .chain(REMOTE_ADDRESS.to_le_bytes())
                .chain(page.iter().copied())
                .collect();
            hardware
                .send(zb_hw::Event::Apsde(ApsdeEvent::DataIndication {
                    indication: DataIndication::new(metadata, bytes),
                    zdo_response_required: false,
                }))
                .await
                .unwrap();
        }

        let reply = timeout(TEST_TIMEOUT, response).await.unwrap().unwrap();
        let page = reply.associated_devices().unwrap();
        assert_eq!(page.count(), 1);
        assert_eq!(page.start_index(), Some(1));
        assert_eq!(page.addresses(), &[0x5678]);
    });
}

#[test]
fn reports_deferred_backend_rejection_through_the_actor_inbox() {
    Runtime::new()
        .expect("runtime must be available")
        .block_on(async {
            let message = tracked_reply_failure(TransmissionError::Rejected.into()).await;

            assert!(matches!(
                message,
                Message::ReplyTransmissionFailed {
                    error: zb_hw::Error::Transmission(TransmissionError::Rejected)
                }
            ));
        });
}

#[test]
fn reports_deferred_acknowledgement_failure_through_the_actor_inbox() {
    Runtime::new()
        .expect("runtime must be available")
        .block_on(async {
            let status = ConfirmStatus::Aps(ApsStatus::NoAcknowledgement);
            let message =
                tracked_reply_failure(TransmissionError::Confirmation(status).into()).await;

            assert!(matches!(
                message,
                Message::ReplyTransmissionFailed {
                    error: zb_hw::Error::Transmission(
                        TransmissionError::Confirmation(received)
                    )
                } if received == status
            ));
        });
}

#[test]
fn actor_handles_hardware_shutdown_while_endpoint_query_is_pending() {
    Runtime::new()
        .expect("runtime must be available")
        .block_on(async {
            let (started, query_started) = oneshot::channel();
            let (release_query, release) = oneshot::channel();
            let (ncp, driver) = DelayedEndpointDriver {
                started: Mutex::new(Some(started)),
                release: Mutex::new(Some(release)),
                ..DelayedEndpointDriver::default()
            }
            .into_actor(NCP_CHANNEL_SIZE);
            let driver = tokio::spawn(driver);
            let (aps_messages, _aps_receiver) = channel(CHANNEL_SIZE);
            let (events, _event_receiver) = channel(CHANNEL_SIZE);
            let zdp = Transceiver::spawn(
                ncp,
                Aps::new(aps_messages),
                EventSink::new(events),
                Descriptor::default(),
                &crate::CoordinatorConfig::default(),
            );

            zdp.send(Message::Received {
                indication: active_endpoint_request(),
                response_required: true,
                scope: Some(ZdpOperationScope::default()),
            })
            .await
            .expect("ZDP actor accepts the request");
            timeout(TEST_TIMEOUT, query_started)
                .await
                .expect("endpoint query must start")
                .expect("endpoint query start sender remains available");
            zdp.send(Message::HardwareUnavailable)
                .await
                .expect("ZDP actor accepts hardware shutdown");
            timeout(TEST_TIMEOUT, zdp.closed())
                .await
                .expect("pending endpoint query must not block actor shutdown");

            release_query
                .send(())
                .expect("driver still waits for endpoint query completion");
            drop(zdp);
            timeout(TEST_TIMEOUT, driver)
                .await
                .expect("driver actor must stop after ZDP shutdown")
                .expect("driver actor task must not panic");
        });
}

#[test]
fn ignores_server_request_when_hardware_does_not_require_a_response() {
    let (started, _query_started) = oneshot::channel();
    let (_release_query, release) = oneshot::channel();
    let (ncp, _driver) = DelayedEndpointDriver {
        started: Mutex::new(Some(started)),
        release: Mutex::new(Some(release)),
        ..DelayedEndpointDriver::default()
    }
    .into_actor(NCP_CHANNEL_SIZE);
    let (aps_messages, _aps_receiver) = channel(CHANNEL_SIZE);
    let (events, _event_receiver) = channel(CHANNEL_SIZE);
    let (zdp_inbox, _zdp_messages) = channel(CHANNEL_SIZE);
    let mut transceiver = Transceiver::new(
        ncp,
        Aps::new(aps_messages),
        EventSink::new(events),
        Descriptor::default(),
        zdp_inbox.downgrade(),
    );

    transceiver.handle_message_received(
        active_endpoint_request(),
        false,
        Some(ZdpOperationScope::default()),
    );

    assert!(transceiver.server_operations.is_empty());
}

#[test]
fn network_down_quarantines_a_submission_that_completed_outside_the_actor() {
    Runtime::new()
        .expect("runtime must be available")
        .block_on(async {
            let (started, _query_started) = oneshot::channel();
            let (_release_query, release) = oneshot::channel();
            let (ncp, driver) = DelayedEndpointDriver {
                started: Mutex::new(Some(started)),
                release: Mutex::new(Some(release)),
                ..DelayedEndpointDriver::default()
            }
            .into_actor(NCP_CHANNEL_SIZE);
            let driver = tokio::spawn(driver);
            let (aps_inbox, mut aps_messages) = channel(CHANNEL_SIZE);
            let (events, _event_receiver) = channel(CHANNEL_SIZE);
            let (zdp_inbox, mut zdp_messages) = channel(CHANNEL_SIZE);
            let mut transceiver = Transceiver::new(
                ncp,
                Aps::new(aps_inbox.clone()),
                EventSink::new(events),
                Descriptor::default(),
                zdp_inbox.downgrade(),
            );
            let device = Device::new(REMOTE_ADDRESS).expect("test device ID is valid");
            let request = communication_request(device);
            let (response, result) = oneshot::channel();

            transceiver.communicate(device, request, response);
            let ApsMessage::Transmit {
                request, response, ..
            } = aps_messages
                .recv()
                .await
                .expect("submission reaches the APS actor")
            else {
                panic!("expected APS transmission");
            };
            let original_sequence = request.asdu()[SEQUENCE_OFFSET];
            let (_completion, deferred) = oneshot::channel();
            let transmission =
                TransmissionResponse::test_new(deferred, APS_COUNTER, aps_inbox.downgrade());
            response
                .send(Ok(transmission))
                .expect("submission task still waits for APS handoff");
            let stale_completion = timeout(TEST_TIMEOUT, zdp_messages.recv())
                .await
                .expect("submission completion must be queued")
                .expect("ZDP actor inbox remains available");

            assert!(transceiver.handle_actor_message(Message::NetworkDown));
            assert!(matches!(
                result.await,
                Ok(Err(Error::Hardware(HardwareError::Transmission(
                    TransmissionError::Network(zb_hw::NetworkError::NetworkDown)
                ))))
            ));
            assert!(transceiver.handle_actor_message(stale_completion));

            let request = communication_request(device);
            let (next_sequence, token, _response) = transceiver
                .responses
                .try_register_with_metadata(
                    |sequence| Ok(ZdpKey::from_command(device, sequence, &request)),
                    None,
                )
                .expect("another transaction sequence remains available");
            assert_ne!(next_sequence, original_sequence);
            transceiver.responses.discard(token);

            drop(transceiver);
            drop(aps_inbox);
            drop(zdp_inbox);
            timeout(TEST_TIMEOUT, driver)
                .await
                .expect("driver actor must stop after transceiver shutdown")
                .expect("driver actor task must not panic");
        });
}

#[test]
fn server_operation_admission_recovers_and_ignores_stale_completions() {
    Runtime::new().unwrap().block_on(async {
        let (aps, aps_messages) = channel(CHANNEL_SIZE);
        drop(aps_messages);
        let (inbox, mut messages) = channel(CHANNEL_SIZE);
        let mut actor = bookkeeping_actor(Aps::new(aps), inbox.downgrade());
        actor.server_operations.set_limit(NO_WORK_LIMIT);
        actor.handle_message_received(
            active_endpoint_request(),
            true,
            Some(ZdpOperationScope::default()),
        );
        assert!(actor.server_operations.is_empty());

        actor.server_operations.set_limit(CHANNEL_SIZE);
        actor.handle_message_received(
            active_endpoint_request(),
            true,
            Some(ZdpOperationScope::default()),
        );
        actor.handle_message_received(
            active_endpoint_request(),
            true,
            Some(ZdpOperationScope::default()),
        );
        let Message::ServerOperationFinished { id: previous } =
            timeout(TEST_TIMEOUT, messages.recv())
                .await
                .unwrap()
                .unwrap()
        else {
            panic!("expected server completion")
        };
        actor.handle_actor_message(Message::ServerOperationFinished { id: previous });
        assert!(
            actor.server_operations.is_empty(),
            "only one request was admitted"
        );

        actor.handle_message_received(
            active_endpoint_request(),
            true,
            Some(ZdpOperationScope::default()),
        );
        let Message::ServerOperationFinished { id: current } =
            timeout(TEST_TIMEOUT, messages.recv())
                .await
                .unwrap()
                .unwrap()
        else {
            panic!("expected server completion")
        };
        assert_ne!(previous, current);
        actor.handle_actor_message(Message::ServerOperationFinished { id: previous });
        assert!(!actor.server_operations.is_empty());
        actor.handle_actor_message(Message::ServerOperationFinished { id: current });
        assert!(actor.server_operations.is_empty());
    });
}

#[test]
fn submission_admission_recovers_after_failure_and_shutdown_fails_pending_callers() {
    Runtime::new().unwrap().block_on(async {
        let (aps, mut aps_messages) = channel(CHANNEL_SIZE);
        let (inbox, mut messages) = channel(CHANNEL_SIZE);
        let mut actor = bookkeeping_actor(Aps::new(aps), inbox.downgrade());
        let device = Device::new(REMOTE_ADDRESS).unwrap();
        actor.submissions.set_limit(NO_WORK_LIMIT);
        let (response, result) = oneshot::channel();
        actor.communicate(device, communication_request(device), response);
        assert!(matches!(result.await, Ok(Err(Error::SendError))));
        assert!(aps_messages.try_recv().is_err());

        actor.submissions.set_limit(CHANNEL_SIZE);
        let (response, first_result) = oneshot::channel();
        actor.communicate(device, communication_request(device), response);
        let (response, rejected_result) = oneshot::channel();
        actor.communicate(device, communication_request(device), response);
        assert!(matches!(rejected_result.await, Ok(Err(Error::SendError))));
        let ApsMessage::Transmit { response, .. } = timeout(TEST_TIMEOUT, aps_messages.recv())
            .await
            .unwrap()
            .unwrap()
        else {
            panic!("expected APS handoff")
        };
        response.send(Err(Error::SendError)).unwrap();
        let completion = timeout(TEST_TIMEOUT, messages.recv())
            .await
            .unwrap()
            .unwrap();
        actor.handle_actor_message(completion);
        assert!(matches!(first_result.await, Ok(Err(Error::SendError))));
        assert!(actor.submissions.has_capacity());

        let (response, pending_result) = oneshot::channel();
        actor.communicate(device, communication_request(device), response);
        assert!(!actor.submissions.has_capacity());
        assert!(!actor.handle_actor_message(Message::HardwareUnavailable));
        assert!(matches!(
            pending_result.await,
            Ok(Err(Error::Hardware(HardwareError::ActorUnavailable)))
        ));
        assert!(actor.submissions.has_capacity());
    });
}

/// An actor whose unused hardware receiver is closed; APS is controlled by each test.
fn bookkeeping_actor(aps: Aps, inbox: WeakSender<Message>) -> Transceiver {
    let (started, _started) = oneshot::channel();
    let (_release, release) = oneshot::channel();
    let (ncp, _driver) = DelayedEndpointDriver {
        started: Mutex::new(Some(started)),
        release: Mutex::new(Some(release)),
        ..DelayedEndpointDriver::default()
    }
    .into_actor(NCP_CHANNEL_SIZE);
    let (events, _events) = channel(CHANNEL_SIZE);
    Transceiver::new(
        ncp,
        aps,
        EventSink::new(events),
        Descriptor::default(),
        inbox,
    )
}

async fn tracked_reply_failure(error: zb_hw::Error) -> Message {
    let (aps_inbox, _aps_messages) = channel::<ApsMessage>(CHANNEL_SIZE);
    let (completion, result) = oneshot::channel();
    let transmission = TransmissionResponse::test_new(result, APS_COUNTER, aps_inbox.downgrade());
    let (zdp_inbox, mut zdp_messages) = channel(CHANNEL_SIZE);
    track_reply_completion(transmission, zdp_inbox.downgrade());

    completion
        .send(Err(error))
        .expect("transmission response must be waiting");
    zdp_messages
        .recv()
        .await
        .expect("deferred failure must reach the ZDP actor inbox")
}

fn active_endpoint_request() -> ReceivedIndication<Frame<Command>> {
    let command: Command = DeviceAndServiceDiscovery::from(ActiveEpReq::new(LOCAL_ADDRESS)).into();
    received_request(Frame::new(SEQUENCE, command), false)
}

fn received_request(frame: Frame<Command>, broadcast: bool) -> ReceivedIndication<Frame<Command>> {
    let destination = if broadcast {
        ReceivedDestination::Broadcast {
            address: Broadcast::RxOnWhenIdle,
            endpoint: Endpoint::Data,
        }
    } else {
        ReceivedDestination::Network {
            address: network_address(LOCAL_ADDRESS),
            endpoint: data_endpoint(),
        }
    };
    let metadata = IndicationMetadata {
        destination,
        source: Source::Network {
            address: network_address(REMOTE_ADDRESS),
            endpoint: data_endpoint(),
        },
        profile_id: Profile::Network.as_u16(),
        cluster_id: frame.data().cluster_id(),
        status: IndicationStatus::success(),
        security: Security::<()>::Unsecured,
        link_quality: LINK_QUALITY,
        rx_time: Instant::now(),
    };

    DataIndication::new(metadata, frame)
}

fn communication_request(device: Device) -> DataRequest<Bytes> {
    let destination: RequestDestination =
        NetworkDestination::new(network_address(device.as_u16()), data_endpoint()).into();
    crate::aps::data_request(
        destination,
        data_endpoint(),
        Metadata::new(Profile::Network, <ActiveEpReq as ClusterSpecific>::ID),
        ActiveEpReq::new(REMOTE_ADDRESS).to_le_stream().collect(),
    )
}

fn data_endpoint() -> IndividualEndpoint {
    IndividualEndpoint::new(Endpoint::Data).expect("data endpoint is individual")
}

fn network_address(address: u16) -> NetworkAddress {
    NetworkAddress::new(address).expect("test NWK address is valid")
}

fn unsupported<T>(operation: Operation) -> Result<T, HardwareError> {
    Err(HardwareError::Unsupported(operation))
}
