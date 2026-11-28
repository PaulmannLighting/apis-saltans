use std::pin::pin;
use std::task::{Context, Poll, Waker};

use bytes::Bytes;
use tokio::sync::mpsc::{Receiver, channel};
use tokio::sync::oneshot;
use zb_aps::apsde::{
    BroadcastAddress, DataRequest, IndividualEndpoint, NetworkAddress, NetworkDestination,
    RequestDestination,
};
use zb_core::endpoint::Application;
use zb_core::short_id::Broadcast;
use zb_core::types::{Bool, String, Uint8, Uint16};
use zb_core::{Direction, Endpoint, GroupId, IeeeAddress};
use zb_zcl::ias::zone::{IasCieAddress, Writable};
use zb_zcl::on_off::SendReport;
use zb_zcl::scenes::{ExtensionFieldSets, SceneData, SceneTableExtension};
use zb_zcl::{Cluster, Discrete, Frame, Status, UnsequencedFrame};

use crate::aps::TransmissionResponse;
use crate::correlation::Cancellation;
use crate::response::ApsProtocolResponse;
use crate::zcl::{Message, ZclKey};
use crate::{Attributes, Error, Groups, Scenes, WriteAttributeResult};

const CAPACITY: usize = 1;
const ADDRESS: u16 = 0x1234;
const SEQUENCE: u8 = 0;
const INTERVAL: u16 = 10;
const SCENES_CLUSTER: u16 = zb_core::Cluster::Scenes.as_u16();
const SCENE_GROUP: u16 = 0x1234;
const SCENE_ID: u8 = 7;
const FOCUS: [SceneTableExtension; 4] = [
    SceneTableExtension::OnOff(Bool::TRUE),
    SceneTableExtension::CurrentLevel(Uint8::new(180)),
    SceneTableExtension::CurrentX(Uint16::new(0x616b)),
    SceneTableExtension::CurrentY(Uint16::new(0x607d)),
];
const FOCUS_ADD_PAYLOAD: [u8; 26] = [
    0x34, 0x12, SCENE_ID, 0x02, 0x00, 0x05, b'F', b'o', b'c', b'u', b's', 0x06, 0x00, 0x01, 0x01,
    0x08, 0x00, 0x01, 0xb4, 0x00, 0x03, 0x04, 0x6b, 0x61, 0x7d, 0x60,
];
const FOCUS_VIEW_NAMED: [u8; 30] = [
    0x19, SEQUENCE, 0x01, 0x00, 0x34, 0x12, SCENE_ID, 0x02, 0x00, 0x05, b'F', b'o', b'c', b'u',
    b's', 0x00, 0x03, 0x04, 0x6b, 0x61, 0x7d, 0x60, 0x08, 0x00, 0x01, 0xb4, 0x06, 0x00, 0x01, 0x01,
];
const FOCUS_VIEW_NAMELESS: [u8; 25] = [
    0x19, SEQUENCE, 0x01, 0x00, 0x34, 0x12, SCENE_ID, 0x02, 0x00, 0xff, 0x00, 0x03, 0x04, 0x6b,
    0x61, 0x7d, 0x60, 0x08, 0x00, 0x01, 0xb4, 0x06, 0x00, 0x01, 0x01,
];
const IAS_ZONE_CLUSTER: u16 = zb_core::Cluster::IasZone.as_u16();
const CIE_ADDRESS_ID: u16 = 0x0010;
const SENSITIVITY_ID: u16 = 0x0013;
const SUCCESSFUL_WRITE: [u8; 4] = [0x18, SEQUENCE, 0x04, 0x00];
const PARTIALLY_FAILED_WRITE: [u8; 6] = [0x18, SEQUENCE, 0x04, 0x86, 0x10, 0x00];
const LEGACY_SUCCESSFUL_WRITE: [u8; 6] = [0x18, SEQUENCE, 0x04, 0x00, 0x10, 0x00];
const LEGACY_PARTIALLY_FAILED_WRITE: [u8; 9] =
    [0x18, SEQUENCE, 0x04, 0x86, 0x10, 0x00, 0x00, 0x13, 0x00];

fn endpoint() -> IndividualEndpoint {
    IndividualEndpoint::new(Endpoint::Application(Application::MIN)).expect("individual endpoint")
}

fn destination() -> NetworkDestination {
    NetworkDestination::new(
        NetworkAddress::new(ADDRESS).expect("network address"),
        endpoint(),
    )
}

#[test]
fn group_listing_awaits_transmission_and_protocol_response() {
    let (sender, messages) = channel(CAPACITY);
    let result = complete_request(
        sender.list(destination(), endpoint()),
        messages,
        Err(Error::ProtocolResponseTimeout),
        |_| {},
    );
    assert!(matches!(
        result,
        Poll::Ready(Err(Error::ProtocolResponseTimeout))
    ));
}

#[test]
fn reporting_configuration_awaits_transmission_and_protocol_response() {
    let (sender, messages) = channel(CAPACITY);
    let result = complete_request(
        sender.configure_reporting(
            destination(),
            endpoint(),
            [SendReport::OnOff(Discrete::new(INTERVAL, INTERVAL))],
        ),
        messages,
        Err(Error::ProtocolResponseTimeout),
        |_| {},
    );
    assert!(matches!(
        result,
        Poll::Ready(Err(Error::ProtocolResponseTimeout))
    ));
}

#[test]
fn writing_the_ias_cie_address_returns_its_id_on_success() {
    for reply in [
        SUCCESSFUL_WRITE.as_slice(),
        LEGACY_SUCCESSFUL_WRITE.as_slice(),
    ] {
        assert_eq!(
            complete_write([cie_address()], reply.iter().copied()),
            [Ok(CIE_ADDRESS_ID)],
        );
    }
}

#[test]
fn writing_multiple_attributes_returns_all_ids_in_request_order_on_success() {
    let attributes = [
        Writable::CurrentZoneSensitivityLevel(Uint8::MIN),
        cie_address(),
    ];
    assert_eq!(
        complete_write(attributes, SUCCESSFUL_WRITE),
        [Ok(SENSITIVITY_ID), Ok(CIE_ADDRESS_ID)],
    );
}

#[test]
fn writing_multiple_attributes_reports_partial_failure_in_request_order() {
    for reply in [
        PARTIALLY_FAILED_WRITE.as_slice(),
        LEGACY_PARTIALLY_FAILED_WRITE.as_slice(),
    ] {
        let attributes = [
            Writable::CurrentZoneSensitivityLevel(Uint8::MIN),
            cie_address(),
        ];
        assert_eq!(
            complete_write(attributes, reply.iter().copied()),
            [Ok(SENSITIVITY_ID), Err(CIE_ADDRESS_ID)],
        );
    }
}

fn cie_address() -> Writable {
    Writable::IasCieAddress(IasCieAddress::new(IeeeAddress::default()))
}

fn complete_write<const N: usize>(
    attributes: [Writable; N],
    reply: impl IntoIterator<Item = u8>,
) -> Vec<WriteAttributeResult> {
    let frame = Frame::parse(IAS_ZONE_CLUSTER, reply.into_iter()).expect("valid write response");
    let (sender, messages) = channel(CAPACITY);
    let Poll::Ready(result) = complete_request(
        sender.write(destination(), endpoint(), attributes),
        messages,
        Ok(frame.into_payload()),
        |_| {},
    ) else {
        panic!("expected the write to complete after the response");
    };
    result.expect("write response received")
}

fn complete_request<F, T, V>(
    future: F,
    mut messages: Receiver<Message>,
    reply: Result<Cluster, Error>,
    verify: V,
) -> Poll<Result<T, Error>>
where
    F: Future<Output = Result<T, Error>> + Send,
    V: FnOnce(&DataRequest<UnsequencedFrame<Bytes>>),
{
    let mut future = pin!(future);
    let mut context = Context::from_waker(Waker::noop());
    assert!(future.as_mut().poll(&mut context).is_pending());
    let Message::Communicate {
        request, response, ..
    } = messages.try_recv().expect("request queued")
    else {
        panic!("expected communication");
    };
    verify(&request);
    let (accepted, transmission) = oneshot::channel();
    let (received, protocol) = oneshot::channel::<Result<Cluster, Error>>();
    let (aps, _messages) = channel(CAPACITY);
    let key = ZclKey {
        short_id: ADDRESS,
        remote_endpoint: endpoint().get(),
        local_endpoint: endpoint().get(),
        cluster_id: request.cluster_id(),
        profile_id: request.profile_id(),
        manufacturer_code: None,
        direction: Direction::ServerToClient,
        sequence: SEQUENCE,
    };
    assert!(
        response
            .send(Ok(ApsProtocolResponse::new(
                TransmissionResponse::test_new(transmission, SEQUENCE, aps.downgrade()),
                protocol,
                Cancellation::test_new(key, |_| {}),
            )))
            .is_ok()
    );
    assert!(future.as_mut().poll(&mut context).is_pending());
    accepted.send(Ok(())).expect("transmission awaited");
    assert!(future.as_mut().poll(&mut context).is_pending());
    received.send(reply).expect("response awaited");
    future.as_mut().poll(&mut context)
}

#[test]
fn scenes_provision_and_read_back_a_focus_preset() {
    let (sender, messages) = channel(CAPACITY);
    let group = GroupId::new(SCENE_GROUP);
    let scene = SceneData::new(
        Uint16::new(2),
        String::try_from("Focus").expect("scene name"),
        ExtensionFieldSets::try_from_iter(FOCUS).expect("scene fields"),
    );

    assert!(matches!(
        complete_request(
            sender.add_scene(destination(), endpoint(), group, SCENE_ID, scene),
            messages,
            Ok(scene_reply([
                0x19, SEQUENCE, 0x00, 0x00, 0x34, 0x12, SCENE_ID
            ])),
            |request| {
                assert_eq!(request.destination(), destination().into());
                assert_eq!(request.source_endpoint(), endpoint());
                assert_eq!(request.cluster_id(), SCENES_CLUSTER);
                assert_eq!(request.asdu().header().command_id(), 0x00);
                assert_eq!(request.asdu().payload().as_ref(), FOCUS_ADD_PAYLOAD);
            },
        ),
        Poll::Ready(Ok(())),
    ));

    for (reply, name) in [
        (FOCUS_VIEW_NAMED.as_slice(), "Focus"),
        (FOCUS_VIEW_NAMELESS.as_slice(), ""),
    ] {
        let (sender, messages) = channel(CAPACITY);
        let Poll::Ready(Ok(response)) = complete_request(
            sender.view_scene(destination(), endpoint(), group, SCENE_ID),
            messages,
            Ok(scene_reply(reply.iter().copied())),
            |request| {
                assert_eq!(request.asdu().header().command_id(), 0x01);
                assert_eq!(request.asdu().payload().as_ref(), [0x34, 0x12, SCENE_ID]);
            },
        ) else {
            panic!("expected a successful View Scene reply");
        };
        let stored = response.scene().expect("scene data");
        assert_eq!(stored.scene_name().try_as_str(), Ok(name));
        assert_eq!(stored.transition_time(), Uint16::new(2));
        assert!(
            FOCUS
                .into_iter()
                .all(|field| stored.extension_field_sets().contains(&field))
        );
    }
}

#[test]
fn short_scene_replies_report_device_rejection() {
    let (sender, messages) = channel(CAPACITY);
    let result = complete_request(
        sender.enhanced_view_scene(destination(), endpoint(), None, SCENE_ID),
        messages,
        Ok(scene_reply([
            0x19, SEQUENCE, 0x41, 0x8b, 0x00, 0x00, SCENE_ID,
        ])),
        |request| assert_eq!(request.asdu().payload().as_ref(), [0x00, 0x00, SCENE_ID]),
    );
    assert!(matches!(
        result,
        Poll::Ready(Err(Error::Zcl(Ok(Status::NotFound))))
    ));

    let (sender, messages) = channel(CAPACITY);
    let result = complete_request(
        sender.get_scene_membership(destination(), endpoint(), GroupId::new(SCENE_GROUP)),
        messages,
        Ok(scene_reply([0x19, SEQUENCE, 0x06, 0x85, 0xff, 0x34, 0x12])),
        |_| {},
    );
    assert!(matches!(
        result,
        Poll::Ready(Err(Error::Zcl(Ok(Status::InvalidField))))
    ));

    let (sender, messages) = channel(CAPACITY);
    let result = complete_request(
        sender.remove_scene(destination(), endpoint(), None, SCENE_ID),
        messages,
        Ok(scene_reply([
            0x19, SEQUENCE, 0x02, 0x8b, 0x00, 0x00, SCENE_ID,
        ])),
        |_| {},
    );
    assert!(matches!(
        result,
        Poll::Ready(Err(Error::Zcl(Ok(Status::NotFound))))
    ));
}

#[test]
fn scene_membership_returns_the_device_capacity_and_ids() {
    let (sender, messages) = channel(CAPACITY);
    let Poll::Ready(Ok(response)) = complete_request(
        sender.get_scene_membership(destination(), endpoint(), GroupId::new(SCENE_GROUP)),
        messages,
        Ok(scene_reply([
            0x19, SEQUENCE, 0x06, 0x00, 0xfe, 0x34, 0x12, 0x02, 0x07, 0x08,
        ])),
        |request| assert_eq!(request.asdu().payload().as_ref(), [0x34, 0x12]),
    ) else {
        panic!("expected a successful Get Scene Membership reply");
    };
    assert_eq!(response.capacity(), 0xfe);
    assert_eq!(
        response.scene_list(),
        Some([Uint8::new(7), Uint8::new(8)].as_slice())
    );
}

#[test]
fn recalling_to_a_scene_group_transmits_once_and_awaits_only_transmission() {
    let (sender, mut messages) = channel(CAPACITY);
    let group = GroupId::new(SCENE_GROUP).expect("group ID");
    let destination = RequestDestination::Group {
        address: group,
        broadcast_address: BroadcastAddress::new(Broadcast::AllDevices.as_u16())
            .expect("NWK broadcast selector"),
    };
    let mut future =
        pin!(sender.recall_scene(destination, endpoint(), Some(group), SCENE_ID, None));
    let mut context = Context::from_waker(Waker::noop());
    assert!(future.as_mut().poll(&mut context).is_pending());

    let Message::Transmit { request, response } = messages.try_recv().expect("recall queued")
    else {
        panic!("expected response-free recall");
    };
    assert_eq!(request.destination(), destination);
    assert_eq!(request.source_endpoint(), endpoint());
    assert_eq!(request.cluster_id(), SCENES_CLUSTER);
    assert_eq!(request.asdu().header().command_id(), 0x05);
    assert!(request.asdu().header().control().disable_default_response());
    assert_eq!(request.asdu().payload().as_ref(), [0x34, 0x12, SCENE_ID]);

    let (accepted, transmission) = oneshot::channel();
    let (aps, _messages) = channel(CAPACITY);
    assert!(
        response
            .send(Ok(TransmissionResponse::test_new(
                transmission,
                SEQUENCE,
                aps.downgrade()
            )))
            .is_ok()
    );
    assert!(future.as_mut().poll(&mut context).is_pending());
    accepted.send(Ok(())).expect("transmission awaited");
    assert!(matches!(
        future.as_mut().poll(&mut context),
        Poll::Ready(Ok(()))
    ));

    let invalid = sender.recall_scene(destination, endpoint(), None, SCENE_ID, None);
    assert!(matches!(
        pin!(invalid).poll(&mut context),
        Poll::Ready(Err(Error::InvalidSceneRecallDestination(actual))) if actual == destination
    ));
    assert!(messages.try_recv().is_err());
}

fn scene_reply<I>(bytes: I) -> Cluster
where
    I: IntoIterator<Item = u8>,
{
    Frame::parse(SCENES_CLUSTER, bytes.into_iter())
        .expect("valid Scenes reply")
        .into_payload()
}
