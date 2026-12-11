use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use le_stream::FromLeStream;
use tokio::sync::{mpsc, oneshot};
use tokio::time::timeout;
use zb_zcl::Header;
use zb_zcl::ota_upgrade::{ImageBlockResponse, ImageBlockResponsePayload, ImagePageRequest};

use super::{
    BASE_HEADER_LENGTH, PAGE_MAXIMUM_DATA_SIZE, PAGE_RESPONSE_SPACING, Server, TEST_CHANNEL_SIZE,
    TEST_IMAGE_DATA, TEST_SEQUENCE_NUMBER, TEST_TIMEOUT, TEST_UPDATE_LIMIT, UpdateError,
    accept_query, incoming, receive_raw_zcl, receive_zcl, run_test, schedule, test_image,
};
use crate::aps::tests::recording_driver;
use crate::event::EventSink;
use crate::{CoordinatorConfig, aps, zcl};

#[test]
fn queued_page_packet_rechecks_live_policy_at_driver_admission() {
    for revoke in [false, true] {
        run_test(async {
            let (zcl_inbox, mut requests) = mpsc::channel(TEST_CHANNEL_SIZE);
            let (sender, server) = Server::test_new(zcl_inbox, TEST_UPDATE_LIMIT);
            tokio::spawn(server.run());
            let allowed = Arc::new(AtomicBool::new(true));
            let policy = Arc::clone(&allowed);
            let image = test_image()
                .await
                .with_query_policy(move |_| policy.load(Ordering::Acquire));
            let image_id = image.id();
            let completion = schedule(&sender, image).await;
            receive_zcl(&mut requests).await;
            accept_query(&sender, &mut requests).await;
            let offset = u32::try_from(BASE_HEADER_LENGTH).unwrap();
            sender
                .send(incoming(
                    TEST_SEQUENCE_NUMBER,
                    ImagePageRequest::new(
                        image_id,
                        offset,
                        PAGE_MAXIMUM_DATA_SIZE,
                        u16::from(PAGE_MAXIMUM_DATA_SIZE),
                        PAGE_RESPONSE_SPACING,
                        None,
                    ),
                ))
                .await
                .unwrap();

            let (ncp, driver, observed) = recording_driver();
            let owner = ncp.claim_aps_session().unwrap();
            let config = CoordinatorConfig::default();
            let aps = aps::Transceiver::spawn(ncp, owner.session(), &config);
            let (events, _receiver) = mpsc::channel(TEST_CHANNEL_SIZE);
            let zcl = zcl::Transceiver::spawn(aps, EventSink::new(events), &config);

            // Wait for ZCL and APS to hand off this exact OTA packet. Keep the driver paused.
            let zcl::Message::Reply {
                request,
                sequence_number,
                admission,
                response,
            } = receive_raw_zcl(&mut requests).await
            else {
                panic!("expected page packet")
            };
            let (submitted, queued) = oneshot::channel();
            zcl.send(zcl::Message::Reply {
                request,
                sequence_number,
                admission,
                response: submitted,
            })
            .await
            .unwrap();
            response.send(queued.await.unwrap()).unwrap();
            allowed.store(!revoke, Ordering::Release);
            let actor = tokio::spawn(driver);

            if revoke {
                assert_eq!(
                    timeout(TEST_TIMEOUT, completion).await.unwrap().unwrap(),
                    Err(UpdateError::AuthorizationRevoked)
                );
                drop(zcl);
                timeout(TEST_TIMEOUT, actor).await.unwrap().unwrap();
                assert!(observed.await.is_err(), "revoked bytes reached the driver");
            } else {
                let frame = timeout(TEST_TIMEOUT, observed).await.unwrap().unwrap();
                let mut wire = frame.asdu().iter().copied();
                let header = Header::from_le_stream(&mut wire).unwrap();
                assert_eq!(header.seq(), TEST_SEQUENCE_NUMBER);
                let packet = ImageBlockResponse::from_le_stream(wire).unwrap();
                let ImageBlockResponsePayload::Success(block) = packet.payload() else {
                    panic!("expected image block")
                };
                assert_eq!(block.file_offset(), offset);
                assert_eq!(
                    block.image_data(),
                    &TEST_IMAGE_DATA[..usize::from(PAGE_MAXIMUM_DATA_SIZE)]
                );
                drop(completion);
                drop(zcl);
                timeout(TEST_TIMEOUT, actor).await.unwrap().unwrap();
            }
        });
    }
}
