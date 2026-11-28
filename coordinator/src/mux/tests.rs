use std::future::{Future, poll_fn};
use std::pin::pin;
use std::task::Poll;
use std::time::{Duration, Instant};

use bytes::Bytes;
use le_stream::ToLeStream;
use tokio::runtime::Runtime;
use tokio::sync::mpsc::{Receiver, channel};
use tokio::time::timeout;
use zb_aps::apsde::{
    ConfirmStatus, DataConfirm, DataIndication, Destination, IndicationMetadata, IndicationStatus,
    IndividualEndpoint, NetworkAddress, ReceivedDestination, Security, Source as ApsdeSource,
};
use zb_core::endpoint::Application;
use zb_core::short_id::Broadcast;
use zb_core::{Cluster, ClusterSpecific, Direction, Endpoint, Profile};
use zb_hw::{ApsdeEvent, NetworkEvent};
use zb_zcl::on_off::{Command as OnOffCommand, On};
use zb_zcl::{Command, Frame as ZclFrame, Header as ZclHeader, Scope};
use zb_zdp::{
    ActiveEpReq, Command as ZdpCommand, DeviceAndServiceDiscovery, Frame as ZdpFrame,
    MgmtNwkEnhancedUpdateReq,
};

use super::Mux;
use crate::aps::{Aps, Message as ApsMessage};
use crate::event::EventSink;
use crate::{
    Device, EnhancedUpdateMaskPolicy, Event, MPSC_CHANNEL_SIZE, Network, NetworkError,
    PeerEnhancedUpdateMaskPolicies, ota, zcl, zdp,
};

const TEST_TIMEOUT: Duration = Duration::from_millis(100);
const APPLICATION_EVENT_CHANNEL_SIZE: usize = 1;
const LINK_QUALITY: u8 = 255;
const LOCAL_ADDRESS: u16 = 0;
const REMOTE_ADDRESS: u16 = 0x1234;
const RX_TIME: u64 = 42;
const TX_TIME: u64 = 43;
const APS_COUNTER: u8 = 8;
const ZCL_SEQUENCE: u8 = 9;
const ZDP_SEQUENCE: u8 = 10;

#[test]
fn keep_alive_routes_only_valid_device_sources_to_application_events() {
    Runtime::new()
        .expect("runtime must be available")
        .block_on(async {
            let (mut mux, _aps_messages, mut zcl_messages, mut zdp_messages) = test_mux();
            let (events, mut application_events) = channel(APPLICATION_EVENT_CHANNEL_SIZE);
            mux.events = EventSink::new(events);

            for address in [LOCAL_ADDRESS, REMOTE_ADDRESS] {
                let metadata = IndicationMetadata {
                    destination: ReceivedDestination::Network {
                        address: network_address(LOCAL_ADDRESS),
                        endpoint: individual_endpoint(),
                    },
                    source: ApsdeSource::Network {
                        address: network_address(address),
                        endpoint: individual_endpoint(),
                    },
                    profile_id: Profile::ZigbeeHomeAutomation.as_u16(),
                    cluster_id: Cluster::KeepAlive.as_u16(),
                    status: IndicationStatus::success(),
                    security: Security::<()>::Unsecured,
                    link_quality: LINK_QUALITY,
                    rx_time: RX_TIME,
                };
                mux.handle_data_indication(DataIndication::new(metadata, Bytes::new()), false)
                    .await;

                if address == LOCAL_ADDRESS {
                    assert!(application_events.try_recv().is_err());
                } else {
                    let Event::Device(Device::KeepAlive(activity)) = application_events
                        .try_recv()
                        .expect("device activity must reach the application")
                    else {
                        panic!("expected Keep-Alive event");
                    };
                    assert_eq!(activity.device().as_u16(), REMOTE_ADDRESS);
                    assert_eq!(activity.endpoint(), individual_endpoint());
                }
                assert!(zcl_messages.try_recv().is_err());
                assert!(zdp_messages.try_recv().is_err());
            }
        });
}

#[test]
fn group_replies_use_the_decoder_for_their_aps_source() {
    use zb_zcl::NameDecoder;
    use zb_zcl::groups::ViewGroupResponse;

    use crate::PeerNameDecoders;

    #[derive(Debug)]
    struct Latin1;

    impl NameDecoder for Latin1 {
        fn character_count(&self, octets: &[u8]) -> Option<usize> {
            Some(octets.len())
        }
    }

    impl PeerNameDecoders for Latin1 {
        fn for_source(&self, source: ApsdeSource) -> Option<&dyn NameDecoder> {
            if source.network_address() == Some(network_address(REMOTE_ADDRESS)) {
                Some(self)
            } else {
                None
            }
        }
    }

    const GROUP_REPLY: &[u8] = &[0x09, ZCL_SEQUENCE, 0x01, 0, 0x34, 0x12, 1, 0xe9];
    Runtime::new().unwrap().block_on(async {
        let (mut mux, _aps, mut received, _zdp) = test_mux();
        let indication = |address| {
            let metadata = IndicationMetadata {
                destination: ReceivedDestination::Network {
                    address: network_address(LOCAL_ADDRESS),
                    endpoint: individual_endpoint(),
                },
                source: ApsdeSource::Network {
                    address: network_address(address),
                    endpoint: individual_endpoint(),
                },
                profile_id: Profile::ZigbeeHomeAutomation.as_u16(),
                cluster_id: Cluster::Groups.as_u16(),
                status: IndicationStatus::success(),
                security: Security::<()>::Unsecured,
                link_quality: LINK_QUALITY,
                rx_time: RX_TIME,
            };
            DataIndication::new(metadata, Bytes::from_static(GROUP_REPLY))
        };

        mux.handle_data_indication(indication(REMOTE_ADDRESS), false)
            .await;
        assert!(received.try_recv().is_err());

        mux.peer_policies.names = Some(Box::new(Latin1));
        mux.handle_data_indication(indication(LOCAL_ADDRESS), false)
            .await;
        assert!(received.try_recv().is_err());

        mux.handle_data_indication(indication(REMOTE_ADDRESS), false)
            .await;
        let zcl::Message::Received { indication } = received.try_recv().unwrap() else {
            panic!("expected a ZCL indication");
        };
        let (_, frame) = indication.into_parts();
        let response = ViewGroupResponse::try_from(frame.into_payload()).unwrap();
        assert_eq!(response.group_name().as_bytes(), [0xe9]);
    });
}

#[test]
fn enhanced_network_update_uses_the_mask_policy_for_its_aps_source() {
    #[derive(Debug)]
    struct OmittedMaskPeer;

    impl PeerEnhancedUpdateMaskPolicies for OmittedMaskPeer {
        fn for_source(&self, source: ApsdeSource) -> Option<EnhancedUpdateMaskPolicy> {
            (source.network_address() == Some(network_address(REMOTE_ADDRESS)))
                .then_some(EnhancedUpdateMaskPolicy::PreferOmitted)
        }
    }

    const AMBIGUOUS: &[u8] = &[
        ZDP_SEQUENCE,
        1,
        0,
        8,
        0,
        0,
        0,
        1,
        0,
        0,
        3,
        0x40,
        1,
        0x34,
        0x12,
    ];
    Runtime::new().unwrap().block_on(async {
        let (mut mux, _aps, _zcl, mut zdp) = test_mux();
        mux.peer_policies.enhanced_updates = Some(Box::new(OmittedMaskPeer));
        let endpoint = IndividualEndpoint::new(Endpoint::Data).unwrap();
        for (address, expected_mask) in [(REMOTE_ADDRESS, None), (LOCAL_ADDRESS, Some(0))] {
            let metadata = IndicationMetadata {
                destination: ReceivedDestination::Network {
                    address: network_address(LOCAL_ADDRESS),
                    endpoint,
                },
                source: ApsdeSource::Network {
                    address: network_address(address),
                    endpoint,
                },
                profile_id: Profile::Network.as_u16(),
                cluster_id: MgmtNwkEnhancedUpdateReq::ID,
                status: IndicationStatus::success(),
                security: Security::<()>::Unsecured,
                link_quality: LINK_QUALITY,
                rx_time: RX_TIME,
            };
            mux.handle_data_indication(
                DataIndication::new(metadata, Bytes::from_static(AMBIGUOUS)),
                true,
            )
            .await;
            let zdp::Message::Received { indication, .. } = zdp.try_recv().unwrap() else {
                panic!("expected a ZDP indication");
            };
            let (sequence, command) = indication.into_parts().1.into_parts();
            let request = MgmtNwkEnhancedUpdateReq::try_from(command).unwrap();
            assert_eq!(sequence, ZDP_SEQUENCE);
            assert_eq!(
                request.configuration_bitmask().map(|mask| mask.bits()),
                expected_mask
            );
        }
    });
}

#[test]
fn timestamps_zcl_indication_before_waiting_for_actor_capacity() {
    Runtime::new()
        .expect("runtime must be available")
        .block_on(async {
            let (mux, _aps_messages, mut zcl_messages, _zdp_messages) = test_mux();
            let endpoint = application_endpoint();
            let source_endpoint = individual_endpoint();
            let metadata = IndicationMetadata {
                destination: ReceivedDestination::Network {
                    address: network_address(LOCAL_ADDRESS),
                    endpoint: source_endpoint,
                },
                source: ApsdeSource::Network {
                    address: network_address(REMOTE_ADDRESS),
                    endpoint: source_endpoint,
                },
                profile_id: Profile::ZigbeeHomeAutomation.as_u16(),
                cluster_id: Cluster::OnOff.as_u16(),
                status: IndicationStatus::success(),
                security: Security::<()>::Unsecured,
                link_quality: LINK_QUALITY,
                rx_time: RX_TIME,
            };
            let header = ZclHeader::new(
                Scope::ClusterSpecific,
                Direction::ClientToServer,
                false,
                None,
                ZCL_SEQUENCE,
                <On as Command>::ID,
            );
            let asdu = ZclFrame::new(header, On).to_le_stream().collect();

            let inbox_capacity = mux.zcl.max_capacity();
            for _ in 0..inbox_capacity {
                mux.zcl.try_send(zcl::Message::NetworkDown).unwrap();
            }
            let before_ingress = Instant::now();
            let mut forward = pin!(mux.multiplex_apsde_event(ApsdeEvent::DataIndication {
                indication: DataIndication::new(metadata, asdu),
                zdo_response_required: false,
            }));
            poll_fn(|context| {
                assert!(
                    forward.as_mut().poll(context).is_pending(),
                    "ZCL inbox must apply backpressure"
                );
                Poll::Ready(())
            })
            .await;
            let while_inbox_full = Instant::now();
            for _ in 0..inbox_capacity {
                assert!(matches!(
                    zcl_messages.try_recv(),
                    Ok(zcl::Message::NetworkDown)
                ));
            }
            timeout(TEST_TIMEOUT, forward).await.unwrap();

            let zcl::Message::Received { indication } = zcl_messages
                .recv()
                .await
                .expect("ZCL message must be routed")
            else {
                panic!("expected received ZCL message");
            };
            assert!(matches!(
                indication.metadata().source(),
                ApsdeSource::Network { address, .. }
                    if address.as_u16() == REMOTE_ADDRESS
            ));
            assert!(matches!(
                indication.metadata().destination(),
                ReceivedDestination::Network { endpoint: destination_endpoint, .. }
                    if destination_endpoint.get() == endpoint
            ));
            assert_eq!(indication.metadata().link_quality(), LINK_QUALITY);
            let received_at = *indication.metadata().rx_time();
            assert!((before_ingress..=while_inbox_full).contains(&received_at));
            assert!(matches!(
                indication.asdu().payload(),
                zb_zcl::Cluster::OnOff(OnOffCommand::On(_))
            ));
        });
}

#[test]
fn routes_broadcast_data_indication_to_zdp() {
    Runtime::new()
        .expect("runtime must be available")
        .block_on(async {
            let (mux, _aps_messages, _zcl_messages, mut zdp_messages) = test_mux();
            let source_endpoint =
                IndividualEndpoint::new(Endpoint::Data).expect("data endpoint is individual");
            let metadata = IndicationMetadata {
                destination: ReceivedDestination::Broadcast {
                    address: Broadcast::RxOnWhenIdle,
                    endpoint: Endpoint::Data,
                },
                source: ApsdeSource::Network {
                    address: network_address(REMOTE_ADDRESS),
                    endpoint: source_endpoint,
                },
                profile_id: Profile::Network.as_u16(),
                cluster_id: <ActiveEpReq as ClusterSpecific>::ID,
                status: IndicationStatus::success(),
                security: Security::<()>::Unsecured,
                link_quality: LINK_QUALITY,
                rx_time: RX_TIME,
            };
            let request = ActiveEpReq::new(REMOTE_ADDRESS);
            let asdu = ZdpFrame::new(ZDP_SEQUENCE, request)
                .to_le_stream()
                .collect();

            let before_ingress = Instant::now();
            mux.handle_data_indication(DataIndication::new(metadata, asdu), true)
                .await;

            let zdp::Message::Received {
                indication,
                response_required,
                ..
            } = zdp_messages
                .recv()
                .await
                .expect("ZDP message must be routed")
            else {
                panic!("expected received ZDP message");
            };
            assert!(response_required);
            assert!(matches!(
                indication.metadata().destination(),
                ReceivedDestination::Broadcast {
                    address: Broadcast::RxOnWhenIdle,
                    endpoint: Endpoint::Data
                }
            ));
            assert_eq!(indication.metadata().link_quality(), LINK_QUALITY);
            assert!((before_ingress..=Instant::now()).contains(indication.metadata().rx_time()));
            assert!(matches!(
                indication.asdu().data(),
                ZdpCommand::DeviceAndServiceDiscovery(DeviceAndServiceDiscovery::ActiveEpReq(_))
            ));
        });
}

#[test]
fn network_down_revokes_the_zdp_scope_before_waiting_for_aps() {
    Runtime::new().unwrap().block_on(async {
        let (mut mux, mut aps_messages, mut zcl_messages, mut zdp_messages) = test_mux();
        let old_scope = mux.zdp_scope.clone().unwrap();
        for _ in 0..MPSC_CHANNEL_SIZE {
            mux.aps.network_down().await.unwrap();
        }
        {
            let mut down = pin!(mux.multiplex_network_event(NetworkEvent::Down));
            assert!(
                poll_fn(|context| Poll::Ready(down.as_mut().poll(context)))
                    .await
                    .is_pending()
            );
            assert!(old_scope.is_revoked());
            assert!(aps_messages.recv().await.is_some());
            down.await;
        }
        assert!(mux.zdp_scope.is_none());
        assert!(zcl_messages.recv().await.is_some());
        assert!(matches!(
            zdp_messages.recv().await,
            Some(zdp::Message::NetworkDown)
        ));

        mux.multiplex_network_event(NetworkEvent::Up).await;
        assert!(!mux.zdp_scope.as_ref().unwrap().is_revoked());
        assert!(old_scope.is_revoked());
    });
}

#[test]
fn routes_data_confirmation_to_aps() {
    Runtime::new()
        .expect("runtime must be available")
        .block_on(async {
            let (mux, mut aps_messages, _zcl_messages, _zdp_messages) = test_mux();
            let confirmation = DataConfirm::new(
                Destination::Network {
                    address: network_address(REMOTE_ADDRESS),
                    endpoint: application_endpoint(),
                },
                individual_endpoint(),
                ConfirmStatus::success(),
                TX_TIME,
            );

            mux.multiplex_apsde_event(ApsdeEvent::<u64>::DataConfirm {
                counter: APS_COUNTER,
                confirmation,
            })
            .await;

            assert!(matches!(
                aps_messages.recv().await,
                Some(ApsMessage::Confirm {
                    counter: APS_COUNTER,
                    status, ..
                }) if status.is_success()
            ));
        });
}

#[test]
fn full_application_event_channel_does_not_block_hardware_event_routing() {
    Runtime::new()
        .expect("runtime must be available")
        .block_on(async {
            let (events, _application_events) = channel(APPLICATION_EVENT_CHANNEL_SIZE);
            events
                .send(Event::Network(Network::Down))
                .await
                .expect("application event receiver remains available");
            let (aps_messages, mut aps_receiver) = channel(MPSC_CHANNEL_SIZE);
            let (ota_messages, _ota_receiver) = channel(MPSC_CHANNEL_SIZE);
            let (zcl_messages, _zcl_receiver) = channel(MPSC_CHANNEL_SIZE);
            let (zdp_messages, _zdp_receiver) = channel(MPSC_CHANNEL_SIZE);
            let mut mux = Mux::new(
                EventSink::new(events),
                Aps::new(aps_messages),
                ota_messages,
                zcl_messages,
                zdp_messages,
            );
            let confirmation = DataConfirm::new(
                Destination::Network {
                    address: network_address(REMOTE_ADDRESS),
                    endpoint: application_endpoint(),
                },
                individual_endpoint(),
                ConfirmStatus::success(),
                TX_TIME,
            );

            timeout(TEST_TIMEOUT, async {
                mux.multiplex_network_event(NetworkEvent::Up).await;
                mux.multiplex_apsde_event(ApsdeEvent::<u64>::DataConfirm {
                    counter: APS_COUNTER,
                    confirmation,
                })
                .await;
            })
            .await
            .expect("application backpressure must not block the mux");

            assert!(matches!(
                aps_receiver.recv().await,
                Some(ApsMessage::Confirm {
                    counter: APS_COUNTER,
                    status, ..
                }) if status.is_success()
            ));
        });
}

#[test]
fn full_zdp_inbox_does_not_delay_aps_confirmation() {
    Runtime::new()
        .expect("runtime must be available")
        .block_on(async {
            let (events, _application_events) = channel(MPSC_CHANNEL_SIZE);
            let (aps_messages, mut aps_receiver) = channel(MPSC_CHANNEL_SIZE);
            let (ota_messages, _ota_receiver) = channel(MPSC_CHANNEL_SIZE);
            let (zcl_messages, _zcl_receiver) = channel(MPSC_CHANNEL_SIZE);
            let (zdp_messages, mut zdp_receiver) = channel(1);
            zdp_messages
                .send(zdp::Message::NetworkDown)
                .await
                .expect("ZDP inbox remains available");
            let mux = Mux::new(
                EventSink::new(events),
                Aps::new(aps_messages),
                ota_messages,
                zcl_messages,
                zdp_messages,
            );
            let source_endpoint =
                IndividualEndpoint::new(Endpoint::Data).expect("data endpoint is individual");
            let metadata = IndicationMetadata {
                destination: ReceivedDestination::Broadcast {
                    address: Broadcast::RxOnWhenIdle,
                    endpoint: Endpoint::Data,
                },
                source: ApsdeSource::Network {
                    address: network_address(REMOTE_ADDRESS),
                    endpoint: source_endpoint,
                },
                profile_id: Profile::Network.as_u16(),
                cluster_id: <ActiveEpReq as ClusterSpecific>::ID,
                status: IndicationStatus::success(),
                security: Security::<()>::Unsecured,
                link_quality: LINK_QUALITY,
                rx_time: RX_TIME,
            };
            let asdu = ZdpFrame::new(ZDP_SEQUENCE, ActiveEpReq::new(REMOTE_ADDRESS))
                .to_le_stream()
                .collect();
            let confirmation = DataConfirm::new(
                Destination::Network {
                    address: network_address(REMOTE_ADDRESS),
                    endpoint: application_endpoint(),
                },
                individual_endpoint(),
                ConfirmStatus::success(),
                TX_TIME,
            );

            timeout(TEST_TIMEOUT, async {
                mux.handle_data_indication(DataIndication::new(metadata, asdu), true)
                    .await;
                mux.multiplex_apsde_event(ApsdeEvent::<u64>::DataConfirm {
                    counter: APS_COUNTER,
                    confirmation,
                })
                .await;
            })
            .await
            .expect("ZDP backpressure must not block the hardware event mux");

            assert!(matches!(
                aps_receiver.recv().await,
                Some(ApsMessage::Confirm {
                    counter: APS_COUNTER,
                    status, ..
                }) if status.is_success()
            ));
            assert!(matches!(
                zdp_receiver.recv().await,
                Some(zdp::Message::NetworkDown)
            ));
        });
}

#[test]
fn hardware_event_stream_closure_stops_every_actor_and_emits_a_failure() {
    Runtime::new()
        .expect("runtime must be available")
        .block_on(async {
            let (hardware_events, inbound) = channel::<zb_hw::Event<(), ()>>(MPSC_CHANNEL_SIZE);
            let (events, mut application_events) = channel(MPSC_CHANNEL_SIZE);
            let (aps_messages, mut aps_receiver) = channel(MPSC_CHANNEL_SIZE);
            let (ota_messages, mut ota_receiver) = channel(MPSC_CHANNEL_SIZE);
            let (zcl_messages, mut zcl_receiver) = channel(MPSC_CHANNEL_SIZE);
            let (zdp_messages, mut zdp_receiver) = channel(MPSC_CHANNEL_SIZE);
            let mux = Mux::new(
                EventSink::new(events),
                Aps::new(aps_messages),
                ota_messages,
                zcl_messages,
                zdp_messages,
            );
            drop(hardware_events);

            mux.run(inbound).await;

            assert!(matches!(
                aps_receiver.recv().await,
                Some(ApsMessage::HardwareUnavailable)
            ));
            assert!(matches!(
                ota_receiver.recv().await,
                Some(ota::Message::HardwareUnavailable)
            ));
            assert!(matches!(
                zcl_receiver.recv().await,
                Some(zcl::Message::HardwareUnavailable)
            ));
            assert!(matches!(
                zdp_receiver.recv().await,
                Some(zdp::Message::HardwareUnavailable)
            ));
            assert!(matches!(
                application_events.recv().await,
                Some(Event::Network(Network::Error(
                    NetworkError::HardwareEventStreamClosed
                )))
            ));
        });
}

#[test]
fn managed_hardware_closure_reports_termination_without_event_delivery() {
    Runtime::new().unwrap().block_on(async {
        let (events, _application_events) = channel(MPSC_CHANNEL_SIZE);
        let sink = EventSink::new(events);
        let runtime = crate::CoordinatorRuntime::new(sink.clone());
        let (aps, _aps) = channel(MPSC_CHANNEL_SIZE);
        let (ota, _ota) = channel(MPSC_CHANNEL_SIZE);
        let (zcl, _zcl) = channel(MPSC_CHANNEL_SIZE);
        let (zdp, _zdp) = channel(MPSC_CHANNEL_SIZE);
        let mux = Mux::new(sink, Aps::new(aps), ota, zcl, zdp);
        let (hardware, incoming) = channel::<zb_hw::Event<(), ()>>(MPSC_CHANNEL_SIZE);
        drop(hardware);
        runtime.enter(|| crate::runtime::spawn_actor("multiplexer", mux.run(incoming)));
        assert_eq!(
            timeout(TEST_TIMEOUT, runtime.wait()).await.unwrap(),
            crate::RuntimeExit::HardwareEventStreamClosed
        );
    });
}

#[test]
fn full_aps_inbox_does_not_delay_other_terminal_notifications() {
    Runtime::new()
        .expect("runtime must be available")
        .block_on(async {
            let (events, _application_events) = channel(MPSC_CHANNEL_SIZE);
            let (aps_messages, mut aps_receiver) = channel(1);
            let (ota_messages, mut ota_receiver) = channel(1);
            let (zcl_messages, mut zcl_receiver) = channel(1);
            let (zdp_messages, mut zdp_receiver) = channel(1);
            aps_messages
                .send(ApsMessage::NetworkDown)
                .await
                .expect("APS inbox remains available");
            let mut mux = Mux::new(
                EventSink::new(events),
                Aps::new(aps_messages),
                ota_messages,
                zcl_messages,
                zdp_messages,
            );

            let shutdown = tokio::spawn(async move {
                mux.hardware_event_stream_closed().await;
            });

            timeout(TEST_TIMEOUT, async {
                assert!(matches!(
                    ota_receiver.recv().await,
                    Some(ota::Message::HardwareUnavailable)
                ));
                assert!(matches!(
                    zcl_receiver.recv().await,
                    Some(zcl::Message::HardwareUnavailable)
                ));
                assert!(matches!(
                    zdp_receiver.recv().await,
                    Some(zdp::Message::HardwareUnavailable)
                ));
            })
            .await
            .expect("one full actor inbox must not delay the other terminal notifications");
            assert!(!shutdown.is_finished());

            assert!(matches!(
                aps_receiver.recv().await,
                Some(ApsMessage::NetworkDown)
            ));
            assert!(matches!(
                aps_receiver.recv().await,
                Some(ApsMessage::HardwareUnavailable)
            ));
            shutdown.await.expect("mux shutdown must complete");
        });
}

fn test_mux() -> (
    Mux,
    Receiver<ApsMessage>,
    Receiver<zcl::Message>,
    Receiver<zdp::Message>,
) {
    let (events, _application_events) = channel(MPSC_CHANNEL_SIZE);
    let (aps_messages, aps_receiver) = channel(MPSC_CHANNEL_SIZE);
    let (ota_messages, _ota_receiver) = channel(MPSC_CHANNEL_SIZE);
    let (zcl_messages, zcl_receiver) = channel(MPSC_CHANNEL_SIZE);
    let (zdp_messages, zdp_receiver) = channel(MPSC_CHANNEL_SIZE);
    (
        Mux::new(
            EventSink::new(events),
            Aps::new(aps_messages),
            ota_messages,
            zcl_messages,
            zdp_messages,
        ),
        aps_receiver,
        zcl_receiver,
        zdp_receiver,
    )
}

const fn application_endpoint() -> Endpoint {
    Endpoint::Application(Application::MIN)
}

const fn individual_endpoint() -> IndividualEndpoint {
    IndividualEndpoint::new(application_endpoint()).expect("application endpoint is individual")
}

const fn network_address(address: u16) -> NetworkAddress {
    NetworkAddress::new(address).expect("test NWK address is valid")
}
