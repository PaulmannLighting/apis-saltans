use std::future::poll_fn;
use std::mem::replace;
use std::ops::ControlFlow;
use std::sync::Arc;
use std::task::Poll;

use le_stream::ToLeStream;
use log::{debug, trace, warn};
use tokio::sync::mpsc::{Receiver, Sender, WeakSender};
use tokio::sync::oneshot;
use zb_aps::apsde::{IndividualEndpoint, NetworkDestination};
use zb_core::{Cluster, Direction, FullAddress, IeeeAddress};
use zb_zcl::global::default_response::DefaultResponse;
use zb_zcl::ota_upgrade::{
    Command as OtaCommand, ImageBlock, ImageBlockRequest, ImageBlockResponse,
    ImageBlockResponsePayload, ImageId, ImageNotify, ImageNotifyPayload, ImagePageRequest,
    QueryJitter, QueryNextImageRequest, QueryNextImageResponse, QueryResponse,
    QuerySpecificFileRequest, QuerySpecificFileResponse, UpgradeEndRequest, UpgradeEndResponse,
    UpgradeIncompleteReason,
};
use zb_zcl::{Command, Directed, Scope, Scoped, Status, UnsequencedFrame, UnsequencedHeader};

use self::lifecycle::Lifecycle;
use self::operations::{OperationOutcome, Operations};
use super::authorization::{Acceptance, Grant};
use super::image::ImageTransfer;
use super::page_transfer::{PageProgress, PageTransfer};
use super::state::RequestContext;
use super::{
    CURRENT_TIME_IMMEDIATE, Image, OTA_PROFILE, Request, UPGRADE_TIME_IMMEDIATE, UpdateError,
    UpdateResult, UpdateTimeouts, network_destination, reply_zcl, request,
    request_from_unsequenced_frame, send_zcl, zcl,
};

mod lifecycle;
mod operations;

#[cfg(test)]
mod tests;

/// Command routed from the OTA server to one destination transfer task.
pub(super) enum TransferMessage {
    /// Replace the image offered by the existing destination task.
    Replace(Box<Offer>),

    /// Invalidate outstanding replies before the server rejects an unverified source.
    WithdrawAcceptance { withdrawn: oneshot::Sender<()> },

    /// Cancel an update whose caller dropped or explicitly cancelled its future.
    Cancel {
        /// Generation of the update that owned the cancellation signal.
        generation: u64,
    },

    /// Expire one lifecycle deadline.
    Deadline {
        /// Generation of the update that scheduled the deadline.
        generation: u64,
        /// Deadline that expired.
        deadline: Deadline,
    },

    /// Stop the update because the hardware event source is unavailable.
    HardwareUnavailable,

    /// Process an OTA request received from the destination.
    Request {
        context: RequestContext,
        command: OtaCommand,
    },
}

/// Complete resources and lifecycle policy for one OTA image offer.
pub(super) struct Offer {
    /// Complete address of the update target.
    pub(super) target: FullAddress,
    /// Remote OTA client endpoint.
    pub(super) target_endpoint: IndividualEndpoint,
    /// Local OTA server endpoint used as the APS source.
    pub(super) source_endpoint: IndividualEndpoint,
    /// Offered image.
    pub(super) image: Image,
    /// Deadlines selected for the offer.
    pub(super) timeouts: UpdateTimeouts,
    /// Resolves when the caller drops or cancels its update future.
    pub(super) cancellation: oneshot::Receiver<()>,
    /// Reports the update's terminal result.
    pub(super) completion: oneshot::Sender<UpdateResult>,
}

/// Normal completion notification from a destination transfer task.
pub(super) struct TransferExit {
    pub(super) destination: NetworkDestination,
    pub(super) completion: oneshot::Sender<UpdateResult>,
    pub(super) result: UpdateResult,
}

/// One long-lived OTA update task for a single destination endpoint.
pub(super) struct Transfer {
    zcl: Sender<zcl::Message>,
    target: FullAddress,
    target_endpoint: IndividualEndpoint,
    source_endpoint: IndividualEndpoint,
    image: ImageTransfer,
    completion: oneshot::Sender<UpdateResult>,
    messages: Receiver<TransferMessage>,
    operations: Operations,
    lifecycle: Lifecycle,
    accepted_query: Option<Acceptance>,
}

/// Lifecycle deadline enforced for an OTA update.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(super) enum Deadline {
    /// The client has not accepted the offered image.
    Discovery,

    /// The client stopped requesting image data.
    BlockInactivity,

    /// The complete exchange exceeded its maximum duration.
    TotalTransfer,
}

struct ImageRange {
    offset: usize,
    length: usize,
}

/// Fields shared by image block and page requests when validating a byte range.
#[derive(Clone, Copy)]
struct RequestedRange {
    image: ImageId,
    file_offset: u32,
    maximum_data_size: u8,
    node_address: Option<IeeeAddress>,
    page_size: Option<u16>,
}

enum TransferEvent {
    Message(TransferMessage),

    InboxClosed,

    Operation(OperationOutcome),
}

impl Transfer {
    /// Create a destination transfer around its initial image and command mailbox.
    pub(super) fn new(
        zcl: Sender<zcl::Message>,
        sender: WeakSender<TransferMessage>,
        offer: Offer,
        messages: Receiver<TransferMessage>,
    ) -> Self {
        let Offer {
            target,
            target_endpoint,
            source_endpoint,
            image,
            timeouts,
            cancellation,
            completion,
        } = offer;
        Self {
            zcl,
            target,
            target_endpoint,
            source_endpoint,
            image: image.into_transfer(),
            completion,
            messages,
            operations: Operations::default(),
            lifecycle: Lifecycle::new(sender, timeouts, cancellation),
            accepted_query: None,
        }
    }

    /// Run the destination transfer until it reaches a terminal outcome.
    pub(super) async fn run(mut self) -> TransferExit {
        self.lifecycle.start();
        self.notify();
        let result = loop {
            let event = self.next_event().await;
            if let ControlFlow::Break(result) = self.handle_event(event) {
                break result;
            }
        };
        self.accepted_query = None;
        self.lifecycle.abort();
        let destination = self.destination();
        drop(self.operations);
        TransferExit {
            destination,
            completion: self.completion,
            result,
        }
    }

    /// Poll inbox messages before operation completions, preserving replacement priority.
    async fn next_event(&mut self) -> TransferEvent {
        poll_fn(|context| {
            if let Poll::Ready(message) = self.messages.poll_recv(context) {
                return Poll::Ready(
                    message.map_or(TransferEvent::InboxClosed, TransferEvent::Message),
                );
            }
            self.operations
                .poll_finished(context)
                .map(TransferEvent::Operation)
        })
        .await
    }

    /// Apply one event or return the terminal update result.
    fn handle_event(&mut self, event: TransferEvent) -> ControlFlow<UpdateResult> {
        match event {
            TransferEvent::Message(message) => self.handle_message(message),
            TransferEvent::InboxClosed => ControlFlow::Break(Err(UpdateError::TransferTask)),
            TransferEvent::Operation(OperationOutcome::Complete(Ok(())))
                if self.authorized_query().is_none() =>
            {
                ControlFlow::Break(Err(UpdateError::AuthorizationRevoked))
            }
            TransferEvent::Operation(OperationOutcome::Complete(result)) => {
                ControlFlow::Break(result)
            }
            TransferEvent::Operation(OperationOutcome::Continue) => ControlFlow::Continue(()),
        }
    }

    /// Handle all mailbox messages, ignoring lifecycle signals from superseded offers.
    fn handle_message(&mut self, message: TransferMessage) -> ControlFlow<UpdateResult> {
        match message {
            TransferMessage::Replace(replacement) => self.replace(*replacement),
            TransferMessage::WithdrawAcceptance { withdrawn } => {
                self.withdraw_acceptance();
                let _result = withdrawn.send(());
            }
            TransferMessage::HardwareUnavailable => {
                return ControlFlow::Break(Err(UpdateError::HardwareEventStreamClosed));
            }
            TransferMessage::Cancel { generation } if generation == self.lifecycle.generation() => {
                return ControlFlow::Break(Err(UpdateError::Cancelled));
            }
            TransferMessage::Deadline {
                generation,
                deadline,
            } if generation == self.lifecycle.generation() => {
                return ControlFlow::Break(Err(deadline.error()));
            }
            TransferMessage::Cancel { .. } | TransferMessage::Deadline { .. } => {}
            TransferMessage::Request { context, command } => self.handle_request(context, command),
        }
        ControlFlow::Continue(())
    }

    /// Dispatch an OTA command and reset inactivity only when it represents accepted activity.
    fn handle_request(&mut self, context: RequestContext, command: OtaCommand) {
        trace!(
            "Processing OTA command from {}: {command:?}",
            context.destination
        );
        let accepted = match command {
            OtaCommand::QueryNextImageRequest(request) => self.query_next_image(context, &request),
            OtaCommand::ImageBlockRequest(request) => self.image_block(context, *request),
            OtaCommand::ImagePageRequest(request) => self.image_page(context, *request),
            OtaCommand::QuerySpecificFileRequest(request) => {
                self.query_specific_file(context, *request)
            }
            OtaCommand::UpgradeEndRequest(request) => {
                self.upgrade_end(context, *request);
                false
            }
            OtaCommand::ImageNotify(_)
            | OtaCommand::QueryNextImageResponse(_)
            | OtaCommand::ImageBlockResponse(_)
            | OtaCommand::UpgradeEndResponse(_)
            | OtaCommand::QuerySpecificFileResponse(_) => {
                debug!(
                    "Ignoring server-to-client OTA command from {}",
                    context.destination
                );
                false
            }
        };
        if accepted {
            self.lifecycle.record_activity();
        }
    }

    /// Replace the current image without replacing the destination task.
    fn replace(&mut self, offer: Offer) {
        let Offer {
            target,
            target_endpoint,
            source_endpoint,
            image,
            timeouts,
            cancellation,
            completion,
        } = offer;
        self.accepted_query = None;
        self.operations = Operations::default();
        let previous = replace(&mut self.completion, completion);
        let _result = previous.send(Err(UpdateError::Superseded));
        self.target = target;
        self.target_endpoint = target_endpoint;
        self.source_endpoint = source_endpoint;
        self.image = image.into_transfer();
        self.lifecycle.replace(timeouts, cancellation);
        self.notify();
    }

    /// Announce the currently offered image and track its hardware response.
    fn notify(&mut self) {
        let image_id = self.image.id();
        let destination = self.destination();
        let zcl = self.zcl.clone();
        trace!("Offering OTA image {image_id:?} to {destination}");
        let query_jitter =
            QueryJitter::new(QueryJitter::MAX).expect("the declared maximum query jitter is valid");
        let notification = ImageNotify::new(ImageNotifyPayload::FileVersion {
            query_jitter,
            image: image_id,
        });
        let frame = UnsequencedFrame::from_command(notification);
        let request = request_from_unsequenced_frame(
            destination.into(),
            self.source_endpoint,
            OTA_PROFILE,
            Cluster::OtaUpgrade.as_u16(),
            frame,
        );
        self.spawn_operation(async move {
            let result = transmit_command(&zcl, request).await;
            operation_outcome(result, None)
        });
    }

    /// Answer a device's discovery query with its compatible scheduled image.
    fn query_next_image(
        &mut self,
        context: RequestContext,
        request: &QueryNextImageRequest,
    ) -> bool {
        let accepted = self
            .image
            .upgrade_file_destination()
            .is_none_or(|address| address == self.target.ieee_address())
            && self.image.permits_query(request);
        let response = if accepted {
            if self
                .accepted_query
                .as_ref()
                .is_none_or(|acceptance| !acceptance.0.matches(request))
            {
                self.withdraw_acceptance();
                self.accepted_query = Some(Acceptance::new(
                    self.image.clone(),
                    request.clone(),
                    self.operations.failure_reporter(),
                ));
            }
            query_success(&self.image)
        } else {
            self.withdraw_acceptance();
            QueryResponse::NoImageAvailable
        };
        self.spawn_reply(context, QueryNextImageResponse::new(response), None);
        accepted
    }

    /// Answer a destination-restricted query after validating its metadata.
    fn query_specific_file(
        &mut self,
        context: RequestContext,
        request: QuerySpecificFileRequest,
    ) -> bool {
        let request_address = request.request_node_address();
        let authorized = self.target.ieee_address() == request_address
            && self.image.upgrade_file_destination() == Some(request_address);
        let response = if !authorized || self.authorized_query().is_none() {
            QueryResponse::NotAuthorized
        } else if self.image.id() != request.image()
            || self.image.zigbee_stack_version() != request.zigbee_stack_version()
        {
            QueryResponse::NoImageAvailable
        } else {
            query_success(&self.image)
        };
        let accepted = matches!(response, QueryResponse::Success { .. });
        self.spawn_reply(context, QuerySpecificFileResponse::new(response), None);
        accepted
    }

    /// Return the current grant only while its accepted evidence still satisfies policy.
    fn authorized_query(&mut self) -> Option<Arc<Grant>> {
        let grant = &self.accepted_query.as_ref()?.0;
        if grant.is_valid() {
            Some(Arc::clone(grant))
        } else {
            self.withdraw_acceptance();
            None
        }
    }

    /// Stop pending replies while preserving terminal failures for this offer.
    fn withdraw_acceptance(&mut self) {
        if self.accepted_query.take().is_some() {
            self.operations.withdraw();
        }
    }

    /// Start a generation-owned operation that reads and returns one requested image block.
    fn image_block(&mut self, context: RequestContext, request: ImageBlockRequest) -> bool {
        let Some(grant) = self.authorized_query() else {
            self.spawn_default_response(
                context,
                <ImageBlockRequest as Command>::ID,
                Status::NotAuthorized,
                None,
            );
            return false;
        };
        let range = match requested_range(
            self.target,
            &self.image,
            RequestedRange {
                image: request.image(),
                file_offset: request.file_offset(),
                maximum_data_size: request.maximum_data_size(),
                node_address: request.request_node_address(),
                page_size: None,
            },
        ) {
            Ok(range) => range,
            Err(status) => {
                self.spawn_default_response(
                    context,
                    <ImageBlockRequest as Command>::ID,
                    status,
                    None,
                );
                return false;
            }
        };
        let zcl = self.zcl.clone();
        self.spawn_operation(async move {
            image_block_operation(&zcl, &grant, context, request, range).await
        });
        true
    }

    /// Start a paced image-page operation owned by this destination task.
    fn image_page(&mut self, context: RequestContext, request: ImagePageRequest) -> bool {
        let request_command_id = <ImagePageRequest as Command>::ID;
        let Some(grant) = self.authorized_query() else {
            self.spawn_default_response(context, request_command_id, Status::NotAuthorized, None);
            return false;
        };
        if request.page_size() == 0 {
            self.spawn_default_response(
                context,
                request_command_id,
                Status::MalformedCommand,
                None,
            );
            return false;
        }

        let range = match requested_range(
            self.target,
            &self.image,
            RequestedRange {
                image: request.image(),
                file_offset: request.file_offset(),
                maximum_data_size: request.maximum_data_size(),
                node_address: request.request_node_address(),
                page_size: Some(request.page_size()),
            },
        ) {
            Ok(range) => range,
            Err(status) => {
                self.spawn_default_response(context, request_command_id, status, None);
                return false;
            }
        };
        let zcl = self.zcl.clone();
        self.spawn_operation(async move {
            image_page_operation(zcl, grant, context, request, range).await
        });
        true
    }

    /// Complete or acknowledge an upgrade attempt according to the client status.
    fn upgrade_end(&mut self, context: RequestContext, end: UpgradeEndRequest) {
        let request_command_id = <UpgradeEndRequest as Command>::ID;
        if self.image.id() != end.image() {
            self.spawn_default_response(
                context,
                request_command_id,
                Status::NoImageAvailable,
                None,
            );
            return;
        }

        let error = match end {
            UpgradeEndRequest::Complete(complete) => {
                let Some(grant) = self.authorized_query() else {
                    self.spawn_default_response(
                        context,
                        request_command_id,
                        Status::NotAuthorized,
                        None,
                    );
                    return;
                };
                let response = UpgradeEndResponse::new(
                    complete.image(),
                    CURRENT_TIME_IMMEDIATE,
                    UPGRADE_TIME_IMMEDIATE,
                );
                let request = request(
                    context.destination.into(),
                    context.source_endpoint,
                    OTA_PROFILE,
                    Cluster::OtaUpgrade.as_u16(),
                    response,
                );
                let zcl = self.zcl.clone();
                self.spawn_operation(async move {
                    OperationOutcome::Complete(
                        grant.reply(&zcl, context.sequence_number, request).await,
                    )
                });
                return;
            }
            UpgradeEndRequest::Incomplete(request) => match request.reason() {
                UpgradeIncompleteReason::Abort => UpdateError::Aborted,
                UpgradeIncompleteReason::InvalidImage => UpdateError::InvalidImage,
                UpgradeIncompleteReason::RequireMoreImage => UpdateError::RequireMoreImage,
            },
        };
        self.spawn_default_response(
            context,
            request_command_id,
            Status::Success,
            Some(Err(error)),
        );
    }

    /// Spawn one reply operation inside this destination transfer.
    fn spawn_reply<T>(
        &mut self,
        context: RequestContext,
        command: T,
        completion: Option<UpdateResult>,
    ) where
        T: Command + Directed + Scoped + ToLeStream,
    {
        let request = request(
            context.destination.into(),
            context.source_endpoint,
            OTA_PROFILE,
            Cluster::OtaUpgrade.as_u16(),
            command,
        );
        self.spawn_reply_request(context.sequence_number, request, completion);
    }

    /// Spawn an operation attributed to the current offer.
    fn spawn_operation<T>(&mut self, operation: T)
    where
        T: Future<Output = OperationOutcome> + Send + 'static,
    {
        self.operations.spawn(operation);
    }

    /// Spawn a global default-response operation inside this destination transfer.
    fn spawn_default_response(
        &mut self,
        context: RequestContext,
        request_command_id: u8,
        status: Status,
        completion: Option<UpdateResult>,
    ) {
        let request = default_response_request(context, request_command_id, status);
        self.spawn_reply_request(context.sequence_number, request, completion);
    }

    /// Send a prepared reply in a generation-owned operation and apply its completion policy.
    fn spawn_reply_request(
        &mut self,
        sequence_number: u8,
        request: Request,
        completion: Option<UpdateResult>,
    ) {
        let zcl = self.zcl.clone();
        self.spawn_operation(async move {
            let result = transmit_reply(&zcl, sequence_number, request).await;
            operation_outcome(result, completion)
        });
    }

    const fn destination(&self) -> NetworkDestination {
        network_destination(self.target.short_id(), self.target_endpoint)
    }
}

impl Deadline {
    const fn error(self) -> UpdateError {
        match self {
            Self::Discovery => UpdateError::DiscoveryTimeout,
            Self::BlockInactivity => UpdateError::BlockInactivityTimeout,
            Self::TotalTransfer => UpdateError::TotalTransferTimeout,
        }
    }
}

async fn image_block_operation(
    zcl: &Sender<zcl::Message>,
    grant: &Arc<Grant>,
    context: RequestContext,
    block_request: ImageBlockRequest,
    range: ImageRange,
) -> OperationOutcome {
    let data = match read_image_range(&grant.image, range.offset, range.length).await {
        Ok(data) => data,
        Err(status) => {
            return transmit_request_error(
                zcl,
                context,
                <ImageBlockRequest as Command>::ID,
                status,
            )
            .await;
        }
    };

    let block = ImageBlock::try_new(block_request.image(), block_request.file_offset(), data)
        .expect("requested OTA blocks never exceed the client's u8 maximum data size");
    let response = ImageBlockResponse::new(ImageBlockResponsePayload::Success(block));
    let request = request(
        context.destination.into(),
        context.source_endpoint,
        OTA_PROFILE,
        Cluster::OtaUpgrade.as_u16(),
        response,
    );
    operation_outcome(
        grant.reply(zcl, context.sequence_number, request).await,
        None,
    )
}

async fn image_page_operation(
    zcl: Sender<zcl::Message>,
    grant: Arc<Grant>,
    context: RequestContext,
    page_request: ImagePageRequest,
    range: ImageRange,
) -> OperationOutcome {
    let first_block = match read_image_range(&grant.image, range.offset, range.length).await {
        Ok(data) => data,
        Err(status) => {
            return transmit_request_error(
                &zcl,
                context,
                <ImagePageRequest as Command>::ID,
                status,
            )
            .await;
        }
    };

    let progress = PageProgress::new(&page_request, grant.image.len())
        .expect("page dimensions were validated before starting the operation");
    let operation = PageTransfer::new(zcl, grant, context, progress);
    operation_outcome(operation.run(first_block).await, None)
}

async fn transmit_request_error(
    zcl: &Sender<zcl::Message>,
    context: RequestContext,
    request_command_id: u8,
    status: Status,
) -> OperationOutcome {
    let completion = (status == Status::Failure).then_some(Err(UpdateError::ImageTransfer));
    let request = default_response_request(context, request_command_id, status);
    operation_outcome(
        transmit_reply(zcl, context.sequence_number, request).await,
        completion,
    )
}

fn default_response_request(
    context: RequestContext,
    request_command_id: u8,
    status: Status,
) -> Request {
    let response = DefaultResponse::new(request_command_id, status.into());
    let frame = UnsequencedFrame::new(
        UnsequencedHeader::new(
            Scope::Global,
            Direction::ServerToClient,
            true,
            None,
            <DefaultResponse as Command>::ID,
        ),
        response.to_le_stream().collect(),
    );
    request_from_unsequenced_frame(
        context.destination.into(),
        context.source_endpoint,
        OTA_PROFILE,
        Cluster::OtaUpgrade.as_u16(),
        frame,
    )
}

const fn query_success(image: &ImageTransfer) -> QueryResponse {
    QueryResponse::Success {
        image: image.id(),
        image_size: image.image_size(),
    }
}

fn operation_outcome(result: UpdateResult, completion: Option<UpdateResult>) -> OperationOutcome {
    match result {
        Ok(()) => completion.map_or(OperationOutcome::Continue, OperationOutcome::Complete),
        Err(error) => OperationOutcome::Complete(Err(error)),
    }
}

async fn transmit_command(zcl: &Sender<zcl::Message>, request: Request) -> UpdateResult {
    let Some(()) = send_zcl(zcl, request).await else {
        return Err(UpdateError::Transmission);
    };
    Ok(())
}

async fn transmit_reply(
    zcl: &Sender<zcl::Message>,
    sequence_number: u8,
    request: Request,
) -> UpdateResult {
    let Some(()) = reply_zcl(zcl, sequence_number, request).await else {
        return Err(UpdateError::Transmission);
    };
    Ok(())
}

fn requested_range(
    target: FullAddress,
    image: &ImageTransfer,
    request: RequestedRange,
) -> Result<ImageRange, Status> {
    if image.id() != request.image {
        return Err(Status::NoImageAvailable);
    }
    if request.maximum_data_size == 0 {
        return Err(Status::MalformedCommand);
    }
    if !request_address_is_authorized(target, image, request.node_address) {
        return Err(Status::NotAuthorized);
    }

    let offset = usize::try_from(request.file_offset).map_err(|_| Status::MalformedCommand)?;
    if offset >= image.len() {
        return Err(Status::MalformedCommand);
    }
    let mut length = usize::from(request.maximum_data_size);
    if let Some(page_size) = request.page_size {
        length = length.min(usize::from(page_size));
    }
    let end = offset.saturating_add(length).min(image.len());
    Ok(ImageRange {
        offset,
        length: end - offset,
    })
}

pub(super) async fn read_image_range(
    image: &ImageTransfer,
    offset: usize,
    length: usize,
) -> Result<Box<[u8]>, Status> {
    image.read_range(offset, length).await.map_err(|error| {
        warn!("Failed to read OTA image data: {error}");
        Status::Failure
    })
}

fn request_address_is_authorized(
    target: FullAddress,
    image: &ImageTransfer,
    request_node_address: Option<IeeeAddress>,
) -> bool {
    if let Some(request_address) = request_node_address
        && target.ieee_address() != request_address
    {
        return false;
    }

    image
        .upgrade_file_destination()
        .is_none_or(|destination| target.ieee_address() == destination)
}
