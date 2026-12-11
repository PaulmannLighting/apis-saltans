use std::io::{self, Cursor, SeekFrom};
use std::pin::Pin;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::task::{Context, Poll};

use bytes::Bytes;
use tokio::io::{AsyncRead, AsyncSeek, ReadBuf};
use tokio::sync::{mpsc, oneshot};
use tokio::time::timeout;
use zb_zcl::ota_upgrade::ImageBlockRequest;

use super::{
    BASE_HEADER_LENGTH, PAGE_MAXIMUM_DATA_SIZE, ParseImage, Server, TEST_CHANNEL_SIZE,
    TEST_SEQUENCE_NUMBER, TEST_TIMEOUT, TEST_UPDATE_LIMIT, UpdateError, accept_query,
    assert_data_denied, incoming, receive_zcl, run_test, schedule, test_image, test_image_bytes,
};

/// Parse the header normally, then let the test hold the first payload read in progress.
struct PausedReader {
    bytes: Cursor<Bytes>,
    started: Option<oneshot::Sender<()>>,
    resume: oneshot::Receiver<()>,
}

impl ParseImage for PausedReader {}

impl AsyncRead for PausedReader {
    fn poll_read(
        mut self: Pin<&mut Self>,
        cx: &mut Context<'_>,
        buf: &mut ReadBuf<'_>,
    ) -> Poll<io::Result<()>> {
        if self.bytes.position() >= u64::try_from(BASE_HEADER_LENGTH).unwrap() {
            if let Some(started) = self.started.take() {
                started.send(()).unwrap();
            }
            if Pin::new(&mut self.resume).poll(cx).is_pending() {
                return Poll::Pending;
            }
        }
        Pin::new(&mut self.bytes).poll_read(cx, buf)
    }
}

impl AsyncSeek for PausedReader {
    fn start_seek(mut self: Pin<&mut Self>, position: SeekFrom) -> io::Result<()> {
        Pin::new(&mut self.bytes).start_seek(position)
    }

    fn poll_complete(mut self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<io::Result<u64>> {
        Pin::new(&mut self.bytes).poll_complete(cx)
    }
}

#[test]
fn revocation_and_replacement_during_a_payload_read_prevent_block_transmission() {
    for replace in [false, true] {
        run_test(async {
            let (zcl, mut receiver) = mpsc::channel(TEST_CHANNEL_SIZE);
            let (sender, server) = Server::test_new(zcl, TEST_UPDATE_LIMIT);
            tokio::spawn(server.run());
            let (started, reading) = oneshot::channel();
            let (mut resume, wait) = oneshot::channel();
            let reader = PausedReader {
                bytes: Cursor::new(test_image_bytes(None, None)),
                started: Some(started),
                resume: wait,
            };
            let allowed = Arc::new(AtomicBool::new(true));
            let policy = Arc::clone(&allowed);
            let image = reader
                .parse()
                .await
                .unwrap()
                .with_query_policy(move |_| policy.load(Ordering::Acquire));
            let block = ImageBlockRequest::new(
                image.id(),
                u32::try_from(BASE_HEADER_LENGTH).unwrap(),
                PAGE_MAXIMUM_DATA_SIZE,
                None,
                None,
            );
            let completion = schedule(&sender, image).await;
            receive_zcl(&mut receiver).await;
            accept_query(&sender, &mut receiver).await;
            sender
                .send(incoming(TEST_SEQUENCE_NUMBER, block))
                .await
                .unwrap();
            timeout(TEST_TIMEOUT, reading).await.unwrap().unwrap();

            if replace {
                let _replacement = schedule(&sender, test_image().await).await;
                assert_eq!(completion.await.unwrap(), Err(UpdateError::Superseded));
                assert!(matches!(
                    receive_zcl(&mut receiver).await,
                    super::ObservedZcl::Transmit { .. }
                ));
                timeout(TEST_TIMEOUT, resume.closed())
                    .await
                    .expect("replacement drops the blocked reader");
                assert_data_denied(&sender, &mut receiver).await;
            } else {
                allowed.store(false, Ordering::Release);
                resume.send(()).unwrap();
                assert_eq!(
                    timeout(TEST_TIMEOUT, completion).await.unwrap().unwrap(),
                    Err(UpdateError::AuthorizationRevoked)
                );
                assert_data_denied(&sender, &mut receiver).await;
            }
        });
    }
}
