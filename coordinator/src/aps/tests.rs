use std::future::poll_fn;
use std::num::NonZeroUsize;
use std::task::Poll;
use std::time::Duration;

use bytes::Bytes;
use tokio::runtime::Runtime;
use tokio::sync::mpsc::channel;
use tokio::sync::oneshot::Receiver;
use zb_aps::TxOptions;
use zb_aps::apsde::{
    BroadcastAddress, ConfirmStatus, DataRequest, IndividualEndpoint, NetworkAddress,
    NetworkDestination, RequestDestination, Status as ApsStatus,
};
use zb_core::endpoint::Application;
use zb_core::short_id::{Broadcast, Device as ShortDevice};
use zb_core::{Endpoint, GroupId, IeeeAddress, Profile};
use zb_hw::{
    ChannelMask, Driver, Error, Error as HardwareError, FoundNetwork, Operation, ScanDuration,
    ScannedChannel, TransmissionError, ZdpOperationScope,
};
use zb_zdp::SimpleDescriptor;

use super::{
    Aps, INITIAL_COUNTER, INITIAL_GENERATION, Message, PendingResponse, Transceiver,
    TransmissionState, TransmissionToken, acknowledged, data_request,
};
use crate::aps::{Metadata, TransmissionResponse};

const CHANNEL_SIZE: usize = 1;
const CLUSTER_ID: u16 = 0x1234;
const DEVICE_ID: u16 = 0x1234;
const FIRST_COUNTER: u8 = 1;
const SECOND_GENERATION: u64 = 1;
const GROUP_ID: u16 = 0x2345;
const SECOND_COUNTER: u8 = 2;
const PAYLOAD: &[u8] = &[0x12, 0x34];
const NCP_CHANNEL_SIZE: NonZeroUsize = NonZeroUsize::MIN;
const TEST_TIMEOUT: Duration = Duration::from_millis(100);

#[derive(Debug)]
struct DelayedDriver {
    acceptance: Option<Receiver<()>>,
    started: Option<tokio::sync::oneshot::Sender<DataRequest<Bytes>>>,
}

impl Driver for DelayedDriver {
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
        _short_id: ShortDevice,
    ) -> Result<IeeeAddress, HardwareError> {
        unsupported(Operation::ShortIdToIeeeAddress)
    }

    async fn ieee_address_to_short_id(
        &mut self,
        _ieee_address: IeeeAddress,
    ) -> Result<ShortDevice, HardwareError> {
        unsupported(Operation::IeeeAddressToShortId)
    }

    async fn transmit(
        &mut self,
        request: DataRequest<Bytes>,
        _counter: u8,
    ) -> Result<(), HardwareError> {
        if let Some(started) = self.started.take() {
            started.send(request).unwrap();
        }
        self.acceptance
            .take()
            .expect("test driver receives one transmission")
            .await
            .expect("test controls backend acceptance");
        Ok(())
    }
}

/// A driver actor whose first transmitted frame is observable and immediately accepted.
pub(crate) fn recording_driver() -> (
    zb_hw::NcpHandle,
    impl Future<Output = ()>,
    Receiver<DataRequest<Bytes>>,
) {
    let (release, acceptance) = tokio::sync::oneshot::channel();
    release.send(()).unwrap();
    let (started, frame) = tokio::sync::oneshot::channel();
    let (ncp, actor) = DelayedDriver {
        acceptance: Some(acceptance),
        started: Some(started),
    }
    .into_actor(NCP_CHANNEL_SIZE);
    (
        ncp,
        async move {
            drop(actor.await);
        },
        frame,
    )
}

fn unsupported<T>(operation: Operation) -> Result<T, HardwareError> {
    Err(HardwareError::Unsupported(operation))
}

const fn application_endpoint() -> Endpoint {
    Endpoint::Application(Application::MIN)
}

const fn individual_endpoint() -> IndividualEndpoint {
    IndividualEndpoint::new(application_endpoint()).expect("application endpoint is individual")
}

fn unicast_destination() -> RequestDestination {
    NetworkDestination::new(
        NetworkAddress::new(DEVICE_ID).expect("test device ID is valid"),
        individual_endpoint(),
    )
    .into()
}

const fn broadcast_destination() -> RequestDestination {
    RequestDestination::Broadcast {
        address: Broadcast::AllDevices,
        endpoint: Endpoint::Broadcast,
    }
}

fn group_destination() -> RequestDestination {
    RequestDestination::Group {
        address: GroupId::new(GROUP_ID).expect("test group ID is valid"),
        broadcast_address: BroadcastAddress::new(Broadcast::AllDevices.as_u16())
            .expect("all-devices is a valid APSDE group broadcast selector"),
    }
}

const fn metadata() -> Metadata {
    Metadata::new(Profile::ZigbeeHomeAutomation, CLUSTER_ID)
}

fn request(
    destination: RequestDestination,
    tx_options: TxOptions,
    payload: Bytes,
) -> DataRequest<Bytes> {
    data_request(destination, individual_endpoint(), metadata(), payload)
        .with_tx_options(tx_options)
}

#[test]
fn waits_for_backend_acceptance_for_unacknowledged_transmission() {
    Runtime::new()
        .expect("runtime must be available")
        .block_on(async {
            let (sender, mut receiver) = channel(CHANNEL_SIZE);
            let aps = Aps::new(sender);
            let metadata = metadata();

            let task = tokio::spawn(async move {
                aps.transmit(
                    data_request(
                        unicast_destination(),
                        individual_endpoint(),
                        metadata,
                        Bytes::from_static(PAYLOAD),
                    )
                    .with_tx_options(TxOptions::empty()),
                )
                .await
            });
            let Message::Transmit {
                request,
                response,
                scope,
                admission: None,
            } = receiver.recv().await.expect("message must be available")
            else {
                panic!("expected APS transmit message");
            };
            assert!(scope.is_none());
            assert_eq!(request.profile_id(), metadata.profile().as_u16());
            assert_eq!(request.cluster_id(), metadata.cluster_id());
            assert_eq!(request.asdu(), PAYLOAD);

            let (acceptance, transmission) = transmission_response(FIRST_COUNTER);
            response
                .send(Ok(transmission))
                .expect("APS response receiver must be available");
            let deferred = task
                .await
                .expect("task must complete")
                .expect("APS actor channel must be available");
            let completion = tokio::spawn(deferred);
            assert!(!completion.is_finished());

            acceptance
                .send(Ok(()))
                .expect("completion remains available");
            assert!(
                completion
                    .await
                    .expect("response task must complete")
                    .is_ok()
            );
        });
}

#[test]
fn returns_deferred_hardware_response_for_acknowledged_transmission() {
    Runtime::new()
        .expect("runtime must be available")
        .block_on(async {
            let (sender, mut receiver) = channel(CHANNEL_SIZE);
            let aps = Aps::new(sender);
            let task = tokio::spawn(async move {
                aps.transmit(request(
                    unicast_destination(),
                    TxOptions::ACKNOWLEDGED_TRANSMISSION,
                    Bytes::new(),
                ))
                .await
            });
            let Message::Transmit { response, .. } =
                receiver.recv().await.expect("message must be available")
            else {
                panic!("expected APS transmit message");
            };

            let (acceptance, transmission) = transmission_response(FIRST_COUNTER);
            response
                .send(Ok(transmission))
                .expect("APS response receiver must be available");
            let deferred = task
                .await
                .expect("task must complete")
                .expect("APS actor channel must be available");
            let completion = tokio::spawn(deferred);
            assert!(!completion.is_finished());

            acceptance
                .send(Ok(()))
                .expect("completion remains available");

            assert!(
                completion
                    .await
                    .expect("response task must complete")
                    .is_ok()
            );
        });
}

#[test]
fn waits_for_backend_acceptance_for_acknowledged_non_unicast_transmissions() {
    Runtime::new()
        .expect("runtime must be available")
        .block_on(async {
            for destination in [group_destination(), broadcast_destination()] {
                let (sender, mut receiver) = channel(CHANNEL_SIZE);
                let aps = Aps::new(sender);

                let task = tokio::spawn(async move {
                    aps.transmit(request(
                        destination,
                        TxOptions::ACKNOWLEDGED_TRANSMISSION,
                        Bytes::new(),
                    ))
                    .await
                });
                let Message::Transmit { response, .. } =
                    receiver.recv().await.expect("message must be available")
                else {
                    panic!("expected APS transmit message");
                };

                let (acceptance, transmission) = transmission_response(FIRST_COUNTER);
                response
                    .send(Ok(transmission))
                    .expect("APS response receiver must be available");
                let deferred = task
                    .await
                    .expect("task must complete")
                    .expect("APS actor channel must be available");
                let completion = tokio::spawn(deferred);
                assert!(!completion.is_finished());

                acceptance
                    .send(Ok(()))
                    .expect("completion remains available");
                assert!(
                    completion
                        .await
                        .expect("response task must complete")
                        .is_ok()
                );
            }
        });
}

#[test]
fn counter_wrap_skips_pending_counters() {
    let mut state = TransmissionState::new();
    state.next_counter = u8::MAX;
    let (pending, _result) = tokio::sync::oneshot::channel();
    state.store_pending_response(transmission_token(u8::MIN), pending);

    assert_eq!(state.allocate().map(|token| token.counter), Some(u8::MAX));
    assert_eq!(
        state.allocate().map(|token| token.counter),
        Some(FIRST_COUNTER)
    );
}

#[test]
fn data_request_preserves_transmission_fields() {
    let request = request(
        unicast_destination(),
        TxOptions::SECURITY_ENABLED,
        Bytes::from_static(PAYLOAD),
    );

    assert_eq!(request.source_endpoint().get(), application_endpoint());
    assert_eq!(request.profile_id(), Profile::ZigbeeHomeAutomation.as_u16());
    assert_eq!(request.cluster_id(), CLUSTER_ID);
    assert_eq!(request.tx_options(), TxOptions::SECURITY_ENABLED);
    assert_eq!(request.asdu(), PAYLOAD);
}

#[test]
fn actor_awaits_acknowledgement_only_for_unicast_requests() {
    let unicast = request(
        unicast_destination(),
        TxOptions::ACKNOWLEDGED_TRANSMISSION,
        Bytes::new(),
    );
    let group = request(
        group_destination(),
        TxOptions::ACKNOWLEDGED_TRANSMISSION,
        Bytes::new(),
    );
    let broadcast = request(
        broadcast_destination(),
        TxOptions::ACKNOWLEDGED_TRANSMISSION,
        Bytes::new(),
    );

    assert!(acknowledged(&unicast));
    assert!(!acknowledged(&group));
    assert!(!acknowledged(&broadcast));
}

#[test]
fn actor_routes_confirmation_while_backend_acceptance_is_pending() {
    Runtime::new()
        .expect("runtime must be available")
        .block_on(async {
            let (acceptance, accepted) = tokio::sync::oneshot::channel();
            let (started, wait_for_start) = tokio::sync::oneshot::channel();
            let (ncp, driver) = DelayedDriver {
                acceptance: Some(accepted),
                started: Some(started),
            }
            .into_actor(NCP_CHANNEL_SIZE);
            let driver = tokio::spawn(driver);
            let owner = ncp.claim_aps_session().unwrap();
            let aps =
                Transceiver::spawn(ncp, owner.session(), &crate::CoordinatorConfig::default());
            let transmission = aps
                .transmit(request(
                    unicast_destination(),
                    TxOptions::ACKNOWLEDGED_TRANSMISSION,
                    Bytes::new(),
                ))
                .await
                .expect("APS actor accepts the transmission");
            tokio::time::timeout(TEST_TIMEOUT, wait_for_start)
                .await
                .unwrap()
                .unwrap();

            tokio::time::timeout(
                TEST_TIMEOUT,
                aps.confirm(INITIAL_COUNTER, ConfirmStatus::success()),
            )
            .await
            .expect("pending backend acceptance must not block confirmation routing")
            .expect("APS actor remains available");
            acceptance
                .send(())
                .expect("driver still waits for backend acceptance");
            tokio::time::timeout(TEST_TIMEOUT, transmission)
                .await
                .expect("buffered confirmation must resolve after backend acceptance")
                .expect("transmission must succeed");

            drop(aps);
            tokio::time::timeout(TEST_TIMEOUT, driver)
                .await
                .expect("driver actor must stop after APS shutdown")
                .expect("driver actor task must not panic");
        });
}

#[test]
fn configured_confirmation_deadline_expires_without_hardware_confirmation() {
    Runtime::new().unwrap().block_on(async {
        let (acceptance, accepted) = tokio::sync::oneshot::channel();
        let (ncp, driver) = DelayedDriver {
            acceptance: Some(accepted),
            started: None,
        }
        .into_actor(NCP_CHANNEL_SIZE);
        let driver = tokio::spawn(driver);
        let config = crate::CoordinatorConfig {
            aps_confirmation_timeout: Duration::ZERO,
            ..crate::CoordinatorConfig::default()
        };
        let owner = ncp.claim_aps_session().unwrap();
        let aps = Transceiver::spawn(ncp, owner.session(), &config);
        let transmission = aps
            .transmit(request(
                unicast_destination(),
                TxOptions::ACKNOWLEDGED_TRANSMISSION,
                Bytes::new(),
            ))
            .await
            .unwrap();
        acceptance.send(()).unwrap();
        assert!(matches!(
            tokio::time::timeout(TEST_TIMEOUT, transmission)
                .await
                .unwrap(),
            Err(HardwareError::Transmission(TransmissionError::Timeout))
        ));
        drop(aps);
        tokio::time::timeout(TEST_TIMEOUT, driver)
            .await
            .unwrap()
            .unwrap();
    });
}

#[test]
fn backend_acceptance_completes_unacknowledged_transmission() {
    Runtime::new()
        .expect("runtime must be available")
        .block_on(async {
            let mut state = TransmissionState::new();
            let (pending_response, _pending_result) = tokio::sync::oneshot::channel();
            let (response, result) = tokio::sync::oneshot::channel();
            state.store_pending_response(transmission_token(FIRST_COUNTER), pending_response);
            let token = transmission_token(SECOND_COUNTER);
            state.store_submission(token, false, response);

            assert!(!state.finish_submission(token, Ok(())));

            assert!(result.await.expect("response must be available").is_ok());
            assert!(state.responses.contains_key(&FIRST_COUNTER));
        });
}

#[test]
fn backend_rejection_completes_transmission_with_error() {
    Runtime::new()
        .expect("runtime must be available")
        .block_on(async {
            let (response, result) = tokio::sync::oneshot::channel();
            let mut state = TransmissionState::new();
            let token = transmission_token(FIRST_COUNTER);
            state.store_submission(token, false, response);

            assert!(!state.finish_submission(token, Err(TransmissionError::Rejected.into()),));

            assert!(matches!(
                result.await.expect("response must be available"),
                Err(Error::Transmission(TransmissionError::Rejected))
            ));
        });
}

#[test]
fn confirmation_can_arrive_before_backend_submission_completion() {
    Runtime::new()
        .expect("runtime must be available")
        .block_on(async {
            let mut state = TransmissionState::new();
            let token = transmission_token(FIRST_COUNTER);
            let (response, mut result) = tokio::sync::oneshot::channel();
            state.store_submission(token, true, response);

            state.handle_confirm(FIRST_COUNTER, ConfirmStatus::success());

            assert!(result.try_recv().is_err());
            assert!(!state.finish_submission(token, Ok(())));
            assert!(result.await.expect("response must be available").is_ok());
            assert!(state.responses.is_empty());
        });
}

#[test]
fn duplicate_acceptance_preserves_the_pending_confirmation() {
    let mut state = TransmissionState::new();
    let token = transmission_token(FIRST_COUNTER);
    let (response, mut result) = tokio::sync::oneshot::channel();
    state.store_submission(token, true, response);

    assert!(state.finish_submission(token, Ok(())));
    assert!(!state.finish_submission(token, Ok(())));
    assert!(result.try_recv().is_err());
    state.handle_confirm(FIRST_COUNTER, ConfirmStatus::success());
    assert!(matches!(result.try_recv(), Ok(Ok(()))));
    assert!(state.responses.is_empty());
    assert!(state.quarantined.is_empty());
}

#[test]
fn cancellation_while_submitting_waits_for_acceptance_before_quarantine() {
    let mut state = TransmissionState::new();
    let token = transmission_token(FIRST_COUNTER);
    let (response, _result) = tokio::sync::oneshot::channel();
    state.store_submission(token, true, response);

    state.cancel(token);

    assert!(state.responses.contains_key(&FIRST_COUNTER));
    assert!(!state.quarantined.contains_key(&FIRST_COUNTER));
    assert!(state.finish_submission(token, Ok(())));
    assert!(!state.responses.contains_key(&FIRST_COUNTER));
    assert_eq!(
        state.quarantined.get(&FIRST_COUNTER),
        Some(&token.generation)
    );
}

#[test]
fn cancelled_unacknowledged_submission_releases_counter_after_acceptance() {
    let mut state = TransmissionState::new();
    let token = transmission_token(FIRST_COUNTER);
    let (response, _result) = tokio::sync::oneshot::channel();
    state.store_submission(token, false, response);

    state.cancel(token);

    assert!(!state.finish_submission(token, Ok(())));
    assert!(!state.responses.contains_key(&FIRST_COUNTER));
    assert!(!state.quarantined.contains_key(&FIRST_COUNTER));
}

#[test]
fn network_down_while_submitting_quarantines_after_acceptance() {
    Runtime::new()
        .expect("runtime must be available")
        .block_on(async {
            let mut state = TransmissionState::new();
            let token = transmission_token(FIRST_COUNTER);
            let (response, result) = tokio::sync::oneshot::channel();
            state.store_submission(token, true, response);

            state.network_down(&TransmissionError::NoRoute.into());

            assert!(matches!(
                result.await.expect("response must be available"),
                Err(Error::Transmission(TransmissionError::NoRoute))
            ));
            assert!(state.responses.contains_key(&FIRST_COUNTER));
            assert!(state.finish_submission(token, Ok(())));
            assert_eq!(
                state.quarantined.get(&FIRST_COUNTER),
                Some(&token.generation)
            );
        });
}

#[test]
fn revoked_aps_reply_skips_driver_and_releases_counter() {
    Runtime::new().unwrap().block_on(async {
        let (acceptance, accepted) = tokio::sync::oneshot::channel();
        let (ncp, driver) = DelayedDriver {
            acceptance: Some(accepted),
            started: None,
        }
        .into_actor(NCP_CHANNEL_SIZE);
        let (inbox, mut messages) = channel(CHANNEL_SIZE);
        let owner = ncp.claim_aps_session().unwrap();
        let session = owner.session();
        let mut actor = Transceiver::new(ncp, session.clone(), inbox.downgrade());
        let scope = ZdpOperationScope::default();
        let acknowledged_reply = || {
            request(
                unicast_destination(),
                TxOptions::ACKNOWLEDGED_TRANSMISSION,
                Bytes::new(),
            )
        };

        let (response, result) = tokio::sync::oneshot::channel();
        assert!(actor.handle_actor_message(Message::Transmit {
            request: acknowledged_reply(),
            scope: Some(scope.clone()),
            admission: None,
            response,
        }));
        let stale_reply = result.await.unwrap().unwrap();
        scope.revoke();
        assert!(actor.handle_actor_message(Message::NetworkDown));
        assert!(matches!(
            stale_reply.await,
            Err(Error::Transmission(TransmissionError::Network(
                zb_hw::NetworkError::NetworkDown
            )))
        ));

        let driver = tokio::spawn(driver);
        let finished = tokio::time::timeout(TEST_TIMEOUT, messages.recv())
            .await
            .unwrap()
            .unwrap();
        let Message::SubmissionFinished {
            token,
            result: Err(Error::ZdpOperationCancelled),
        } = &finished
        else {
            panic!("the revoked reply should have been rejected before driver admission");
        };
        let counter = token.counter;
        assert!(actor.handle_actor_message(finished));
        assert!(!actor.state.responses.contains_key(&counter));
        assert!(!actor.state.quarantined.contains_key(&counter));

        // The new network can use the same counter after the skipped submission.
        actor.state.next_counter = counter;
        let (response, result) = tokio::sync::oneshot::channel();
        assert!(actor.handle_actor_message(Message::Transmit {
            request: acknowledged_reply(),
            scope: Some(ZdpOperationScope::default()),
            admission: None,
            response,
        }));
        let fresh_reply = result.await.unwrap().unwrap();
        acceptance.send(()).unwrap();
        assert!(actor.handle_actor_message(messages.recv().await.unwrap()));
        assert!(actor.handle_actor_message(Message::Confirm {
            counter,
            generation: session.confirm(counter),
            status: ConfirmStatus::success(),
        }));
        assert!(fresh_reply.await.is_ok());
        drop(actor);
        tokio::time::timeout(TEST_TIMEOUT, driver)
            .await
            .unwrap()
            .unwrap();
    });
}

#[test]
fn an_admitted_scoped_reply_reports_driver_acceptance_after_revocation() {
    Runtime::new().unwrap().block_on(async {
        let (acceptance, accepted) = tokio::sync::oneshot::channel();
        let (ncp, driver) = DelayedDriver {
            acceptance: Some(accepted),
            started: None,
        }
        .into_actor(NCP_CHANNEL_SIZE);
        let scope = ZdpOperationScope::default();
        let ncp = ncp.with_zdp_operation_scope(scope.clone());
        let mut driver = std::pin::pin!(driver);
        let mut submitted = std::pin::pin!(ncp.transmit(
            request(
                unicast_destination(),
                TxOptions::ACKNOWLEDGED_TRANSMISSION,
                Bytes::new()
            ),
            FIRST_COUNTER,
        ));
        assert!(
            poll_fn(|context| Poll::Ready(submitted.as_mut().poll(context)))
                .await
                .is_pending()
        );
        assert!(
            poll_fn(|context| Poll::Ready(driver.as_mut().poll(context)))
                .await
                .is_pending()
        );

        scope.revoke();
        acceptance.send(()).unwrap();
        assert!(
            poll_fn(|context| Poll::Ready(driver.as_mut().poll(context)))
                .await
                .is_pending()
        );
        assert!(submitted.await.is_ok());
    });
}

#[test]
fn successful_confirmation_resolves_matching_transmission() {
    Runtime::new()
        .expect("runtime must be available")
        .block_on(async {
            let mut state = TransmissionState::new();
            let (response, result) = tokio::sync::oneshot::channel();
            state.store_pending_response(transmission_token(FIRST_COUNTER), response);

            state.handle_confirm(FIRST_COUNTER, ConfirmStatus::success());

            assert!(result.await.expect("response must be available").is_ok());
            assert!(state.responses.is_empty());
        });
}

#[test]
fn unsuccessful_confirmation_resolves_matching_transmission() {
    Runtime::new()
        .expect("runtime must be available")
        .block_on(async {
            let mut state = TransmissionState::new();
            let (first_response, _first_result) = tokio::sync::oneshot::channel();
            let (second_response, second_result) = tokio::sync::oneshot::channel();
            state.store_pending_response(transmission_token(FIRST_COUNTER), first_response);
            state.store_pending_response(transmission_token(SECOND_COUNTER), second_response);

            let failure = ConfirmStatus::Aps(ApsStatus::NoAcknowledgement);
            state.handle_confirm(SECOND_COUNTER, failure);

            assert!(matches!(
                second_result.await.expect("response must be available"),
                Err(Error::Transmission(
                    TransmissionError::Confirmation(status)
                )) if status == failure
            ));
            assert_eq!(state.responses.len(), CHANNEL_SIZE);
            assert!(state.responses.contains_key(&FIRST_COUNTER));
        });
}

#[test]
fn allocator_does_not_replace_a_pending_transmission_after_wrap() {
    Runtime::new()
        .expect("runtime must be available")
        .block_on(async {
            let mut state = TransmissionState::new();
            let (previous_response, mut previous_result) = tokio::sync::oneshot::channel();
            state.store_pending_response(transmission_token(FIRST_COUNTER), previous_response);
            state.next_counter = FIRST_COUNTER;

            assert_eq!(
                state.allocate().map(|token| token.counter),
                Some(SECOND_COUNTER)
            );
            assert!(previous_result.try_recv().is_err());

            state.handle_confirm(FIRST_COUNTER, ConfirmStatus::success());
            assert!(
                previous_result
                    .await
                    .expect("response is available")
                    .is_ok()
            );
        });
}

#[test]
fn cancelled_counter_remains_quarantined_until_its_late_confirmation() {
    let mut state = TransmissionState::new();
    let token = transmission_token(FIRST_COUNTER);
    let (response, _result) = tokio::sync::oneshot::channel();
    state.store_pending_response(token, response);

    state.cancel(token);

    assert!(state.quarantined.contains_key(&FIRST_COUNTER));
    state.next_counter = FIRST_COUNTER;
    assert_eq!(
        state.allocate().map(|allocated| allocated.counter),
        Some(SECOND_COUNTER)
    );

    state.handle_confirm(FIRST_COUNTER, ConfirmStatus::success());

    assert!(!state.quarantined.contains_key(&FIRST_COUNTER));
    assert!(!state.timeout(token));
    state.next_counter = FIRST_COUNTER;
    assert_eq!(
        state.allocate().map(|allocated| allocated.counter),
        Some(FIRST_COUNTER)
    );
}

#[test]
fn confirmation_timeout_fails_only_its_transmission_and_quarantines_its_counter() {
    Runtime::new()
        .expect("runtime must be available")
        .block_on(async {
            let mut state = TransmissionState::new();
            let token = transmission_token(FIRST_COUNTER);
            let (response, result) = tokio::sync::oneshot::channel();
            state.store_pending_response(token, response);
            let (other_response, mut other_result) = tokio::sync::oneshot::channel();
            state.store_pending_response(transmission_token(SECOND_COUNTER), other_response);

            assert!(state.timeout(token));
            assert!(matches!(
                result.await.expect("response is available"),
                Err(Error::Transmission(TransmissionError::Timeout))
            ));
            assert_eq!(
                state.quarantined.get(&FIRST_COUNTER),
                Some(&token.generation)
            );
            state.next_counter = FIRST_COUNTER;
            let available = state.allocate().expect("other counters are available");
            assert_ne!(available.counter, FIRST_COUNTER);
            assert_ne!(available.counter, SECOND_COUNTER);

            state.handle_confirm(FIRST_COUNTER, ConfirmStatus::success());

            assert!(matches!(
                other_result.try_recv(),
                Err(tokio::sync::oneshot::error::TryRecvError::Empty)
            ));
            state.next_counter = FIRST_COUNTER;
            assert_eq!(
                state.allocate().map(|allocated| allocated.counter),
                Some(FIRST_COUNTER)
            );
            state.handle_confirm(SECOND_COUNTER, ConfirmStatus::success());
            assert!(matches!(other_result.try_recv(), Ok(Ok(()))));
        });
}

#[test]
fn cancelled_transmission_remains_quarantined_after_its_confirmation_deadline() {
    let mut state = TransmissionState::new();
    let token = transmission_token(FIRST_COUNTER);
    let (response, _result) = tokio::sync::oneshot::channel();
    state.store_pending_response(token, response);
    state.cancel(token);

    assert!(state.timeout(token));
    assert_eq!(
        state.quarantined.get(&FIRST_COUNTER),
        Some(&token.generation)
    );
}

#[test]
fn stale_lifecycle_message_does_not_remove_reused_counter() {
    let mut state = TransmissionState::new();
    let stale_token = transmission_token(FIRST_COUNTER);
    let current = TransmissionToken {
        counter: FIRST_COUNTER,
        generation: SECOND_GENERATION,
    };
    let (response, mut result) = tokio::sync::oneshot::channel();
    state.store_pending_response(current, response);

    state.cancel(stale_token);
    assert!(!state.timeout(stale_token));

    assert!(state.responses.contains_key(&FIRST_COUNTER));
    assert!(result.try_recv().is_err());
}

#[test]
fn stale_timeout_does_not_match_newer_quarantine_generation() {
    let mut state = TransmissionState::new();
    let stale_token = transmission_token(FIRST_COUNTER);
    let current = TransmissionToken {
        counter: FIRST_COUNTER,
        generation: SECOND_GENERATION,
    };
    state
        .quarantined
        .insert(current.counter, current.generation);

    assert!(!state.timeout(stale_token));
    assert_eq!(
        state.quarantined.get(&current.counter),
        Some(&current.generation)
    );
}

#[test]
fn allocator_reports_exhaustion_when_every_counter_is_unavailable() {
    let mut state = TransmissionState::new();
    state
        .quarantined
        .extend((u8::MIN..=u8::MAX).map(|counter| (counter, INITIAL_GENERATION)));

    assert_eq!(state.allocate(), None);
}

#[test]
fn network_down_resolves_every_pending_transmission() {
    Runtime::new()
        .expect("runtime must be available")
        .block_on(async {
            let mut state = TransmissionState::new();
            let (first_response, first_result) = tokio::sync::oneshot::channel();
            let (second_response, second_result) = tokio::sync::oneshot::channel();
            state.store_pending_response(transmission_token(FIRST_COUNTER), first_response);
            state.store_pending_response(transmission_token(SECOND_COUNTER), second_response);

            state.network_down(&TransmissionError::NoRoute.into());

            for result in [first_result, second_result] {
                assert!(matches!(
                    result.await.expect("response is available"),
                    Err(Error::Transmission(TransmissionError::NoRoute))
                ));
            }
            assert!(state.responses.is_empty());
            assert!(state.quarantined.contains_key(&FIRST_COUNTER));
            assert!(state.quarantined.contains_key(&SECOND_COUNTER));
        });
}

#[test]
fn hardware_unavailability_resolves_every_pending_transmission() {
    Runtime::new()
        .expect("runtime must be available")
        .block_on(async {
            let mut state = TransmissionState::new();
            let (first_response, first_result) = tokio::sync::oneshot::channel();
            let (second_response, second_result) = tokio::sync::oneshot::channel();
            state.store_pending_response(transmission_token(FIRST_COUNTER), first_response);
            state.store_pending_response(transmission_token(SECOND_COUNTER), second_response);

            state.stop(&Error::ActorUnavailable);

            for result in [first_result, second_result] {
                assert!(matches!(
                    result.await.expect("response is available"),
                    Err(Error::ActorUnavailable)
                ));
            }
            assert!(state.responses.is_empty());
            assert!(state.quarantined.is_empty());
        });
}

fn transmission_response(counter: u8) -> (PendingResponse, TransmissionResponse) {
    let (completion, result) = tokio::sync::oneshot::channel();
    let (inbox, _messages) = channel(CHANNEL_SIZE);
    (
        completion,
        TransmissionResponse::new(result, transmission_token(counter), inbox.downgrade()),
    )
}

const fn transmission_token(counter: u8) -> TransmissionToken {
    TransmissionToken {
        counter,
        generation: INITIAL_GENERATION,
    }
}

#[test]
fn classified_delivery_failure_survives_confirmation_before_acceptance() {
    Runtime::new()
        .expect("runtime must be available")
        .block_on(async {
            let mut state = TransmissionState::new();
            let (response, result) = tokio::sync::oneshot::channel();
            let token = transmission_token(FIRST_COUNTER);
            state.store_submission(token, true, response);
            let failure = ConfirmStatus::Failure(zb_hw::NetworkError::DeliveryFailed);
            state.handle_confirm(FIRST_COUNTER, failure);
            assert!(!state.finish_submission(token, Ok(())));
            let error = crate::Error::from(result.await.expect("response").expect_err("failure"));
            assert_eq!(
                error.network_error(),
                Some(zb_hw::NetworkError::DeliveryFailed)
            );
            assert!(matches!(error, crate::Error::Hardware(Error::Transmission(
                TransmissionError::Confirmation(status)
            )) if status == failure));
        });
}
