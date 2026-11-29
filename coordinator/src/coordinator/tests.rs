use std::num::NonZeroUsize;
use std::time::Duration;

use bytes::Bytes;
use tokio::runtime::Runtime;
use tokio::sync::mpsc::{Sender, channel};
use tokio::time::timeout;
use zb_aps::apsde::{
    ConfirmStatus, DataConfirm, DataRequest, Destination, IndividualEndpoint, NetworkAddress,
    NetworkDestination, RequestDestination,
};
use zb_core::endpoint::Application;
use zb_core::node::Descriptor;
use zb_core::short_id::Device;
use zb_core::{Endpoint, IeeeAddress};
use zb_hw::{
    ApsdeEvent, ChannelMask, Driver, Error as HardwareError, Event as HardwareEvent, FoundNetwork,
    Operation, ScanDuration, ScannedChannel, TransmissionError,
};
use zb_zcl::groups::GetGroupMembership;
use zb_zdp::{ActiveEpReq, SimpleDescriptor};

use crate::{Coordinator, CoordinatorConfig, Error, OnOff, RuntimeExit, RuntimeStatus, Zcl, Zdp};

mod backup;

const ADDRESS: u16 = 0x1234;
const DEADLINE: Duration = Duration::from_secs(2);
const APS_CONFIRMATION_TIMEOUT: Duration = Duration::from_millis(100);
const LONG_TIMEOUT: Duration = Duration::from_secs(60);
const CAPACITY: usize = 4;

struct TestDriver {
    events: Sender<HardwareEvent<(), ()>>,
    recovery: backup::RecoveryState,
    suppress_next_confirmation: bool,
    deferred_confirmations: Option<Sender<HardwareEvent>>,
    #[cfg(feature = "relaxed-view-scene")]
    transmitted: Option<Sender<DataRequest<Bytes>>>,
}

impl TestDriver {
    fn new(events: Sender<HardwareEvent<(), ()>>) -> Self {
        Self {
            events,
            recovery: backup::RecoveryState::default(),
            suppress_next_confirmation: false,
            deferred_confirmations: None,
            #[cfg(feature = "relaxed-view-scene")]
            transmitted: None,
        }
    }
}

impl Driver for TestDriver {
    async fn get_endpoints(&self) -> Result<Box<[SimpleDescriptor]>, HardwareError> {
        unsupported(Operation::GetEndpoints)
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
        let RequestDestination::Network { address, endpoint } = request.destination() else {
            panic!("test expects individual network requests");
        };
        if std::mem::take(&mut self.suppress_next_confirmation) {
            return Ok(());
        }
        self.deferred_confirmations
            .as_ref()
            .unwrap_or(&self.events)
            .send(HardwareEvent::Apsde(ApsdeEvent::DataConfirm {
                counter,
                confirmation: DataConfirm::new(
                    Destination::Network { address, endpoint },
                    request.source_endpoint(),
                    ConfirmStatus::success(),
                    (),
                ),
            }))
            .await
            .expect("coordinator receives confirmations");
        #[cfg(feature = "relaxed-view-scene")]
        if let Some(transmitted) = &self.transmitted {
            transmitted
                .send(request)
                .await
                .expect("test receives requests");
        }
        Ok(())
    }
}

fn unsupported<T>(operation: Operation) -> Result<T, HardwareError> {
    Err(HardwareError::Unsupported(operation))
}

fn destination() -> NetworkDestination {
    NetworkDestination::new(NetworkAddress::new(ADDRESS).unwrap(), source_endpoint())
}

fn source_endpoint() -> IndividualEndpoint {
    IndividualEndpoint::new(Endpoint::Application(Application::MIN)).unwrap()
}

#[cfg(feature = "relaxed-view-scene")]
#[test]
fn relaxed_view_scene_reply_completes_the_pending_coordinator_request() {
    use le_stream::FromLeStream;
    use zb_aps::apsde::{
        DataIndication, IndicationMetadata, IndicationStatus, ReceivedDestination, Security, Source,
    };
    use zb_core::types::Uint16;
    use zb_core::{Cluster, GroupId};
    use zb_zcl::Command;
    use zb_zcl::scenes::{SceneTableExtension, ViewScene, ViewSceneResponse};

    use crate::Scenes;

    const GROUP_ID: u16 = 0x0001;
    const SCENE_ID: u8 = 0xfe;
    const LINK_QUALITY: u8 = 0xff;
    const REPLY_PAYLOAD: [u8; 27] = [
        0x00, 0x01, 0x00, SCENE_ID, 0x02, 0x00, 0x00, // Success, IDs, transition, empty name.
        0x06, 0x00, 0x01, 0x01, 0x08, 0x00, 0x01, 0xb4, // On/Off and Level.
        0x00, 0x03, 0x0d, 0x6b, 0x61, 0x7d, 0x60, 0xff, 0xff, 0x40, 0x00,
        0x01, // Color Control.
    ];
    const REPLY_CONTROL: u8 = 0x19;

    Runtime::new().unwrap().block_on(async {
        let (hardware, incoming) = channel(CAPACITY);
        let (events, _received) = channel(CAPACITY);
        let (transmitted, mut requests) = channel(CAPACITY);
        let mut test_driver = TestDriver::new(hardware.clone());
        test_driver.transmitted = Some(transmitted);
        let (ncp, driver) = test_driver.into_actor(NonZeroUsize::MIN);
        let driver = tokio::spawn(driver);
        let (coordinator, runtime) = Coordinator::start_managed(
            ncp,
            Descriptor::default(),
            incoming,
            events,
            CoordinatorConfig::default(),
        )
        .unwrap();

        let request = coordinator.view_scene(
            destination(),
            source_endpoint(),
            GroupId::new(GROUP_ID),
            SCENE_ID,
        );
        let inject_reply = tokio::spawn(async move {
            let request = requests.recv().await.unwrap();
            assert_eq!(request.cluster_id(), Cluster::Scenes.as_u16());
            let header = zb_zcl::Header::from_le_stream(request.asdu().iter().copied()).unwrap();
            assert_eq!(header.command_id(), ViewScene::ID);
            let reply = [REPLY_CONTROL, header.seq(), ViewSceneResponse::ID]
                .into_iter()
                .chain(REPLY_PAYLOAD)
                .collect::<Bytes>();
            let metadata = IndicationMetadata {
                destination: ReceivedDestination::Network {
                    address: NetworkAddress::new(0).unwrap(),
                    endpoint: source_endpoint(),
                },
                source: Source::Network {
                    address: NetworkAddress::new(ADDRESS).unwrap(),
                    endpoint: source_endpoint(),
                },
                profile_id: request.profile_id(),
                cluster_id: request.cluster_id(),
                status: IndicationStatus::success(),
                security: Security::Unsecured,
                link_quality: LINK_QUALITY,
                rx_time: (),
            };
            hardware
                .send(HardwareEvent::Apsde(ApsdeEvent::DataIndication {
                    indication: DataIndication::new(metadata, reply),
                    zdo_response_required: false,
                }))
                .await
                .unwrap();
        });
        let response = timeout(DEADLINE, request)
            .await
            .expect("the repaired reply completes View Scene")
            .expect("successful View Scene response");
        inject_reply.await.unwrap();
        assert_eq!(response.group_id(), Uint16::new(GROUP_ID));
        assert_eq!(response.scene_id().into_inner(), SCENE_ID);
        let fields = response.scene().unwrap().extension_field_sets();
        assert!(fields.contains(&SceneTableExtension::CurrentX(Uint16::new(0x616b))));
        assert!(fields.contains(&SceneTableExtension::CurrentY(Uint16::new(0x607d))));
        assert!(fields.contains(&SceneTableExtension::ColorLoopTime(Uint16::NONE)));
        assert!(fields.contains(&SceneTableExtension::ColorTemperatureMireds(Uint16::MIN)));
        assert_eq!(
            timeout(DEADLINE, runtime.shutdown()).await.unwrap(),
            RuntimeExit::Shutdown
        );
        drop(coordinator);
        timeout(DEADLINE, driver).await.unwrap().unwrap();
    });
}

#[test]
fn managed_start_applies_inbox_capacity_and_both_protocol_deadlines() {
    Runtime::new().unwrap().block_on(async {
        let (hardware, incoming) = channel(CAPACITY);
        let (events, _received) = channel(CAPACITY);
        let (ncp, driver) = TestDriver::new(hardware).into_actor(NonZeroUsize::MIN);
        let driver = tokio::spawn(driver);
        let config = CoordinatorConfig {
            inbox_capacity: NonZeroUsize::MIN,
            protocol_response_timeout: Duration::ZERO,
            ..CoordinatorConfig::default()
        };
        let (coordinator, runtime) =
            Coordinator::start_managed(ncp, Descriptor::default(), incoming, events, config)
                .unwrap();
        assert_eq!(coordinator.zcl.max_capacity(), NonZeroUsize::MIN.get());
        assert_eq!(coordinator.zdp.max_capacity(), NonZeroUsize::MIN.get());
        assert_eq!(coordinator.ota.max_capacity(), NonZeroUsize::MIN.get());
        let zcl = coordinator
            .communicate_command(
                destination().into(),
                source_endpoint(),
                GetGroupMembership::default(),
            )
            .await
            .unwrap();
        assert!(matches!(
            timeout(DEADLINE, zcl).await.unwrap(),
            Err(Error::ProtocolResponseTimeout)
        ));
        let zdp = Zdp::communicate(
            &coordinator,
            Device::new(ADDRESS).unwrap(),
            ActiveEpReq::new(ADDRESS),
        )
        .await
        .unwrap();
        assert!(matches!(
            timeout(DEADLINE, zdp).await.unwrap(),
            Err(Error::ProtocolResponseTimeout)
        ));
        assert_eq!(
            timeout(DEADLINE, runtime.shutdown()).await.unwrap(),
            RuntimeExit::Shutdown
        );
        drop(coordinator);
        timeout(DEADLINE, driver).await.unwrap().unwrap();
    });
}

#[test]
fn managed_coordinator_keeps_transmitting_after_an_aps_confirmation_timeout() {
    Runtime::new().unwrap().block_on(async {
        let (hardware, incoming) = channel(CAPACITY);
        let (events, _received) = channel(CAPACITY);
        let mut test_driver = TestDriver::new(hardware);
        test_driver.suppress_next_confirmation = true;
        let (ncp, driver) = test_driver.into_actor(NonZeroUsize::MIN);
        let driver = tokio::spawn(driver);
        let config = CoordinatorConfig {
            aps_confirmation_timeout: APS_CONFIRMATION_TIMEOUT,
            ..CoordinatorConfig::default()
        };
        let (coordinator, runtime) =
            Coordinator::start_managed(ncp, Descriptor::default(), incoming, events, config)
                .unwrap();

        assert!(matches!(
            timeout(
                DEADLINE,
                coordinator.on(destination().into(), source_endpoint())
            )
            .await
            .unwrap(),
            Err(Error::Hardware(HardwareError::Transmission(
                TransmissionError::Timeout
            )))
        ));
        timeout(
            DEADLINE,
            coordinator.off(destination().into(), source_endpoint()),
        )
        .await
        .unwrap()
        .expect("subsequent transmission must complete");
        assert_eq!(runtime.status(), RuntimeStatus::Running);
        assert_eq!(
            timeout(DEADLINE, runtime.shutdown()).await.unwrap(),
            RuntimeExit::Shutdown
        );
        drop(coordinator);
        timeout(DEADLINE, driver).await.unwrap().unwrap();
    });
}

#[test]
fn restarted_coordinator_skips_a_counter_with_an_old_confirmation() {
    Runtime::new().unwrap().block_on(async {
        let (old_hardware, old_incoming) = channel(CAPACITY);
        let (deferred, mut replies) = channel(CAPACITY);
        let (events, _received) = channel(CAPACITY);
        let mut test_driver = TestDriver::new(old_hardware);
        test_driver.deferred_confirmations = Some(deferred);
        let (ncp, driver) = test_driver.into_actor(NonZeroUsize::MIN);
        let driver = tokio::spawn(driver);
        let config = CoordinatorConfig::default();
        let (old, old_runtime) = Coordinator::start_managed(
            ncp.clone(), Descriptor::default(), old_incoming, events.clone(), config,
        ).unwrap();
        let task = tokio::spawn(async move { old.on(destination().into(), source_endpoint()).await });
        let old_confirmation = timeout(DEADLINE, replies.recv()).await.unwrap().unwrap();
        let HardwareEvent::Apsde(ApsdeEvent::DataConfirm { counter: old_counter, .. }) = &old_confirmation else {
            panic!("expected old APS confirmation");
        };
        let (hardware, incoming) = channel(CAPACITY);
        let (_concurrent, concurrent_incoming) = channel::<HardwareEvent>(CAPACITY);
        assert!(matches!(Coordinator::start_managed(
            ncp.clone(), Descriptor::default(), concurrent_incoming, events.clone(), config,
        ), Err(HardwareError::ApsSessionInUse)));
        assert_eq!(old_runtime.shutdown().await, RuntimeExit::Shutdown);
        assert!(task.await.unwrap().is_err());

        let (fresh, runtime) = Coordinator::start_managed(
            ncp, Descriptor::default(), incoming, events, config,
        ).unwrap();
        let task = tokio::spawn(async move { fresh.off(destination().into(), source_endpoint()).await });
        let fresh_confirmation = timeout(DEADLINE, replies.recv()).await.unwrap().unwrap();
        let HardwareEvent::Apsde(ApsdeEvent::DataConfirm { counter: fresh_counter, .. }) = &fresh_confirmation else {
            panic!("expected fresh APS confirmation");
        };
        assert_ne!(old_counter, fresh_counter);
        hardware.send(old_confirmation).await.unwrap();
        // A response with a distinct status proves only the fresh confirmation completes the task.
        let status = ConfirmStatus::Aps(zb_aps::apsde::Status::NoAcknowledgement);
        hardware.send(HardwareEvent::Apsde(ApsdeEvent::DataConfirm {
            counter: *fresh_counter,
            confirmation: DataConfirm::new(
                Destination::Network { address: NetworkAddress::new(ADDRESS).unwrap(), endpoint: source_endpoint().get() },
                source_endpoint(), status, (),
            ),
        })).await.unwrap();
        assert!(matches!(timeout(DEADLINE, task).await.unwrap().unwrap(),
            Err(Error::Hardware(HardwareError::Transmission(TransmissionError::Confirmation(actual)))) if actual == status
        ));
        assert_eq!(runtime.shutdown().await, RuntimeExit::Shutdown);
        timeout(DEADLINE, driver).await.unwrap().unwrap();
    });
}

#[test]
fn managed_shutdown_fails_a_pending_exchange_without_waiting_for_its_deadline() {
    Runtime::new().unwrap().block_on(async {
        let (hardware, incoming) = channel(CAPACITY);
        let (events, _received) = channel(CAPACITY);
        let (ncp, driver) = TestDriver::new(hardware).into_actor(NonZeroUsize::MIN);
        let driver = tokio::spawn(driver);
        let config = CoordinatorConfig {
            protocol_response_timeout: LONG_TIMEOUT,
            ..CoordinatorConfig::default()
        };
        let (coordinator, runtime) =
            Coordinator::start_managed(ncp, Descriptor::default(), incoming, events, config)
                .unwrap();
        let response = coordinator
            .communicate_command(
                destination().into(),
                source_endpoint(),
                GetGroupMembership::default(),
            )
            .await
            .unwrap();
        assert_eq!(
            timeout(DEADLINE, runtime.shutdown()).await.unwrap(),
            RuntimeExit::Shutdown
        );
        assert!(timeout(DEADLINE, response).await.unwrap().is_err());
        drop(coordinator);
        timeout(DEADLINE, driver).await.unwrap().unwrap();
    });
}
