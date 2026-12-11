use std::future::poll_fn;
use std::io;
use std::io::{Error, ErrorKind};
use std::pin::pin;
use std::task::Poll;

use tokio::sync::mpsc::Receiver;
use tokio::sync::{mpsc, oneshot};
use zb_core::IeeeAddress;
use zb_zcl::ota_upgrade::{ImageId, QueryNextImageRequest};

use super::source::{ImageSource, ReadRange};
use super::{Header, QueryPolicy};

const TRANSFER_CHANNEL_SIZE: usize = 8;

#[derive(Clone)]
pub struct ImageTransfer {
    header: Header,
    requests: mpsc::Sender<ReadRequest>,
    query_policy: Option<QueryPolicy>,
}

struct ImageTransferTask {
    source: Box<dyn ImageSource>,
    inbound: Receiver<ReadRequest>,
}

struct ReadRequest {
    offset: usize,
    length: usize,
    response: oneshot::Sender<io::Result<Box<[u8]>>>,
}

impl ImageTransfer {
    pub(super) fn spawn(
        header: Header,
        source: Box<dyn ImageSource>,
        query_policy: Option<QueryPolicy>,
    ) -> Self {
        let (requests, inbound) = mpsc::channel(TRANSFER_CHANNEL_SIZE);
        drop(crate::runtime::spawn(
            ImageTransferTask { source, inbound }.run(),
        ));
        Self {
            header,
            requests,
            query_policy,
        }
    }

    pub const fn id(&self) -> ImageId {
        self.header.id()
    }

    pub const fn len(&self) -> usize {
        self.header.image_length()
    }

    pub const fn zigbee_stack_version(&self) -> u16 {
        self.header.zigbee_stack_version()
    }

    pub const fn upgrade_file_destination(&self) -> Option<IeeeAddress> {
        self.header.upgrade_file_destination()
    }

    pub const fn image_size(&self) -> u32 {
        self.header.total_image_size()
    }

    pub fn permits_query(&self, query: &QueryNextImageRequest) -> bool {
        let offered = self.id();
        let current = query.image();
        offered.manufacturer_code() == current.manufacturer_code()
            && offered.image_type() == current.image_type()
            && offered.file_version() > current.file_version()
            && self.header.supports_hardware(query.hardware_version())
            && self
                .query_policy
                .as_ref()
                .is_none_or(|policy| policy(query))
    }

    pub async fn read_range(&self, offset: usize, length: usize) -> io::Result<Box<[u8]>> {
        let end = offset
            .checked_add(length)
            .filter(|end| *end <= self.len())
            .ok_or_else(|| Error::new(ErrorKind::InvalidInput, "invalid OTA image range"))?;
        let header_length = usize::from(self.header.header_length());
        let mut result = Vec::with_capacity(length);
        if offset < header_length {
            let header_end = end.min(header_length);
            result.extend_from_slice(&self.header.as_bytes()[offset..header_end]);
        }
        if end > header_length {
            let source_offset = offset.max(header_length);
            let source_length = end - source_offset;
            let (response, received) = oneshot::channel();
            self.requests
                .send(ReadRequest {
                    offset: source_offset,
                    length: source_length,
                    response,
                })
                .await
                .map_err(|_| Error::other("OTA image transfer task has stopped"))?;
            let payload = received
                .await
                .map_err(|_| Error::other("OTA image transfer response was dropped"))??;
            result.extend_from_slice(&payload);
        }
        Ok(result.into_boxed_slice())
    }
}

impl ImageTransferTask {
    async fn run(mut self) {
        while let Some(mut request) = self.inbound.recv().await {
            let mut read = pin!(self.source.read_range(request.offset, request.length));
            // An invalidated operation may have been the last owner of a blocked payload read.
            let result = poll_fn(|context| {
                if request.response.poll_closed(context).is_ready() {
                    return Poll::Ready(None);
                }
                read.as_mut().poll(context).map(Some)
            })
            .await;
            if let Some(result) = result {
                drop(request.response.send(result));
            }
        }
    }
}
