use std::ops::ControlFlow;
use std::time::Duration;

use tokio::runtime::Builder;
use tokio::sync::{mpsc, oneshot};
use tokio::time::timeout;
use zb_zcl::ota_upgrade::{ImageId, QueryNextImageRequest};

use super::{
    Offer, OperationOutcome, RequestContext, Transfer, TransferMessage, UpdateError, UpdateTimeouts,
};
use crate::ota::tests::{test_address, test_image, test_source_endpoint, test_target_endpoint};

const CAPACITY: usize = 4;
const SEQUENCE: u8 = 1;
const PREVIOUS_VERSION: u32 = 1;
const DEADLINE: Duration = Duration::from_secs(1);

#[test]
fn queued_rejected_discovery_preserves_a_completed_page_failure() {
    Builder::new_current_thread()
        .enable_time()
        .build()
        .unwrap()
        .block_on(async {
            let image = test_image().await;
            let offered = image.id();
            let older = ImageId::new(
                offered.manufacturer_code(),
                offered.image_type(),
                offered.file_version() - PREVIOUS_VERSION,
            );
            let (zcl, _replies) = mpsc::channel(CAPACITY);
            let (inbox, messages) = mpsc::channel(CAPACITY);
            let (_cancel, cancellation) = oneshot::channel();
            let (completion, _result) = oneshot::channel();
            let offer = Offer {
                target: test_address(),
                target_endpoint: test_target_endpoint(),
                source_endpoint: test_source_endpoint(),
                image,
                timeouts: UpdateTimeouts::default(),
                cancellation,
                completion,
            };
            let mut transfer = Transfer::new(zcl, inbox.downgrade(), offer, messages);
            let context = RequestContext {
                destination: transfer.destination(),
                source_endpoint: test_source_endpoint(),
                sequence_number: SEQUENCE,
            };
            assert!(transfer.query_next_image(context, &QueryNextImageRequest::new(older, None)));
            let (finished, completed) = oneshot::channel();
            transfer.spawn_operation(async move {
                finished.send(()).unwrap();
                OperationOutcome::Complete(Err(UpdateError::AuthorizationRevoked))
            });
            completed.await.unwrap();
            inbox
                .send(TransferMessage::Request {
                    context,
                    command: QueryNextImageRequest::new(offered, None).into(),
                })
                .await
                .unwrap();
            let first = transfer.next_event().await;
            assert!(transfer.handle_event(first).is_continue());
            assert!(transfer.accepted_query.is_none());
            let result = timeout(DEADLINE, async {
                loop {
                    let event = transfer.next_event().await;
                    if let ControlFlow::Break(result) = transfer.handle_event(event) {
                        break result;
                    }
                }
            })
            .await
            .unwrap();
            assert_eq!(result, Err(UpdateError::AuthorizationRevoked));
        });
}
