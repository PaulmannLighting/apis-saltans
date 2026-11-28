use std::fmt::Debug;

use bytes::Bytes;
use le_stream::ToLeStream;
use log::trace;
use tokio::sync::mpsc::Sender;
use tokio::sync::oneshot::channel;
use zb_aps::TxOptions;
use zb_aps::apsde::{DataRequest, IndividualEndpoint, RequestDestination, RequestParameters};
use zb_core::{ClusterSpecific, ExpectResponse, Profiled};
pub use zb_zcl::ZclResponseType;
use zb_zcl::global::default_response::DefaultResponse;
use zb_zcl::global::write_attributes_no_response;
use zb_zcl::{Cluster, Command, Directed, Scope, Scoped, Status, UnsequencedFrame};

pub use self::typed_request::ZclRequest;
use crate::zcl::{Message, ResponseExpectation};
use crate::{CommunicationResponse, Coordinator, Error, StatusExt};

mod typed_request;

const DEFAULT_TX_OPTIONS: TxOptions = TxOptions::ACKNOWLEDGED_TRANSMISSION;

/// A deferred typed ZCL response.
///
/// Awaiting this future completes the APS transmission, waits for the correlated ZCL frame, and
/// returns `T` directly. Use [`zb_zcl::MaybeDefault<T>`] to accept either a specific response or
/// a Default Response, or [`DefaultResponse`] for a default-only exchange.
pub type ZclResponse<T> = CommunicationResponse<Cluster, T>;

/// Construct a ZCL data request using a command's profile and cluster identifiers.
pub fn request<T>(
    destination: RequestDestination,
    source_endpoint: IndividualEndpoint,
    command: T,
) -> DataRequest<UnsequencedFrame<Bytes>>
where
    T: ClusterSpecific + Command + Directed + Profiled + Scoped + ToLeStream,
{
    request_with_ids(
        destination,
        source_endpoint,
        T::PROFILE.as_u16(),
        <T as ClusterSpecific>::ID,
        UnsequencedFrame::from_command(command),
    )
}

/// Construct a response-free ZCL data request.
///
/// This sets the disable-default-response flag explicitly. Use [`request`] with
/// [`Zcl::communicate`] when the command has a cluster-specific response.
pub fn request_without_response<T>(
    destination: RequestDestination,
    source_endpoint: IndividualEndpoint,
    command: T,
) -> DataRequest<UnsequencedFrame<Bytes>>
where
    T: ClusterSpecific + Command + Directed + Profiled + Scoped + ToLeStream,
{
    request(destination, source_endpoint, command)
        .map_asdu(|frame| frame.with_disable_default_response(true))
}

/// Construct a ZCL data request using explicitly selected profile and cluster identifiers.
pub const fn request_with_ids(
    destination: RequestDestination,
    source_endpoint: IndividualEndpoint,
    profile_id: u16,
    cluster_id: u16,
    frame: UnsequencedFrame<Bytes>,
) -> DataRequest<UnsequencedFrame<Bytes>> {
    DataRequest::new(
        RequestParameters {
            destination,
            profile_id,
            cluster_id,
            source_endpoint,
        },
        frame,
    )
    .with_tx_options(DEFAULT_TX_OPTIONS)
}

/// Trait for sending ZCL commands.
///
/// `Coordinator` implements this trait directly. Every operation accepts a complete
/// [`DataRequest`], so callers explicitly select the local source endpoint together with the APS
/// destination, profile, cluster, and transmission options.
pub trait Zcl {
    /// Send a ZCL command without waiting for an application-level response.
    ///
    /// Use this for cluster commands that are transmitted as commands or group/broadcast messages.
    /// An individual unicast must disable default responses; use
    /// [`Self::communicate_default`] when a Default Response is expected.
    ///
    /// # Errors
    ///
    /// Returns an [`Error`] if the command cannot be queued or an acknowledged APS transmission
    /// fails.
    fn transmit(
        &self,
        request: DataRequest<UnsequencedFrame<Bytes>>,
    ) -> impl Future<Output = Result<(), Error>> + Send;

    /// Send an individual ZCL unicast and validate its Default Response.
    ///
    /// This method enables default responses on the transmitted frame, waits for APS completion,
    /// verifies that the response names the transmitted command, and returns a ZCL status error
    /// when the remote device rejects the command.
    ///
    /// # Errors
    ///
    /// Returns an [`Error`] if the request cannot be queued, does not address an individual
    /// network endpoint, cannot be transmitted, does not receive a valid matching Default
    /// Response, or carries an unsuccessful ZCL status.
    /// Use [`Self::transmit`] for Write Attributes No Response.
    fn communicate_default(
        &self,
        request: DataRequest<UnsequencedFrame<Bytes>>,
    ) -> impl Future<Output = Result<(), Error>> + Send;

    /// Send a typed cluster command using its associated response type.
    ///
    /// The response type is inferred from the command:
    ///
    /// ```no_run
    /// use apis_saltans_coordinator::{Coordinator, Error, Zcl, ZclResponse};
    /// use zb_aps::apsde::{IndividualEndpoint, RequestDestination};
    /// use zb_zcl::groups::{AddGroup, AddGroupResponse};
    ///
    /// async fn add_group(
    ///     api: &Coordinator,
    ///     destination: RequestDestination,
    ///     endpoint: IndividualEndpoint,
    ///     command: AddGroup,
    /// ) -> Result<ZclResponse<AddGroupResponse>, Error> {
    ///     api.communicate_command(destination, endpoint, command).await
    /// }
    /// ```
    ///
    /// A caller cannot select an unrelated response type:
    ///
    /// ```compile_fail
    /// use apis_saltans_coordinator::{Coordinator, Error, Zcl, ZclResponse};
    /// use zb_aps::apsde::{IndividualEndpoint, RequestDestination};
    /// use zb_zcl::groups::{AddGroup, RemoveGroupResponse};
    ///
    /// async fn mismatched_response(
    ///     api: &Coordinator,
    ///     destination: RequestDestination,
    ///     endpoint: IndividualEndpoint,
    ///     command: AddGroup,
    /// ) -> Result<ZclResponse<RemoveGroupResponse>, Error> {
    ///     api.communicate_command(destination, endpoint, command).await
    /// }
    /// ```
    ///
    /// # Errors
    ///
    /// Returns the same queueing and response errors as [`Self::communicate`].
    fn communicate_command<C>(
        &self,
        destination: RequestDestination,
        source_endpoint: IndividualEndpoint,
        command: C,
    ) -> impl Future<Output = Result<ZclResponse<C::Response>, Error>> + Send
    where
        C: ExpectResponse<Cluster>
            + ClusterSpecific
            + Command
            + Directed
            + Profiled
            + Scoped
            + ToLeStream,
        C::Response: ZclResponseType + Send + Sync + 'static,
    {
        self.communicate_request(ZclRequest::new(
            DataRequest::new(
                RequestParameters {
                    destination,
                    profile_id: C::PROFILE.as_u16(),
                    cluster_id: <C as ClusterSpecific>::ID,
                    source_endpoint,
                },
                command,
            )
            .with_tx_options(DEFAULT_TX_OPTIONS),
        ))
    }

    /// Send a prepared typed request with explicit APS metadata and its associated response type.
    ///
    /// The response type must be `Send + Sync + 'static` for the actor-owned boxed contract.
    /// The contract retains a response type marker and command ID, not the command value.
    ///
    /// # Errors
    ///
    /// Returns the same queueing and response errors as [`Self::communicate`].
    fn communicate_request<C>(
        &self,
        request: ZclRequest<C>,
    ) -> impl Future<Output = Result<ZclResponse<C::Response>, Error>> + Send
    where
        C: Command + ExpectResponse<Cluster>,
        C::Response: ZclResponseType + Send + Sync + 'static;

    /// Send an encoded ZCL command with explicitly supplied response metadata.
    ///
    /// This low-level escape hatch cannot verify that `T` belongs to the encoded
    /// request. Prefer [`Self::communicate_command`] or [`Self::communicate_request`] for typed
    /// commands; those derive the response contract before encoding.
    /// The response type must be `Send + Sync + 'static` for the actor-owned boxed response contract.
    ///
    /// The request destination must be one individual 16-bit NWK endpoint. The returned outer
    /// future queues the request and yields a [`ZclResponse`]. Await that response separately to
    /// complete APS transmission, receive the correlated ZCL response frame, and convert it.
    /// `T` supplies the accepted command headers through [`ZclResponseType`]. Unrelated frames
    /// leave the request pending. Default Responses must additionally name the original
    /// command. If `T` accepts a Default Response (for example [`zb_zcl::MaybeDefault<T>`] or
    /// [`DefaultResponse`]), its status is preserved in the returned value. Otherwise, a Default
    /// Response produces [`Error::Zcl`] for rejection or [`Error::UnexpectedDefaultResponse`] for
    /// success without the required specific result. A matching Default Response always resolves
    /// this one-response exchange, even when the outgoing disable-default-response bit is set.
    ///
    /// # Errors
    ///
    /// The outer future returns an [`Error`] if the request cannot be queued or does not address an
    /// individual NWK endpoint, or if the frame is Write Attributes No Response. Use
    /// [`Self::transmit`] for that command. Awaiting the returned [`ZclResponse`] returns an
    /// [`Error`] if APS transmission or protocol reception fails, or if the raw frame cannot be
    /// converted into `T`.
    fn communicate<T>(
        &self,
        request: DataRequest<UnsequencedFrame<Bytes>>,
    ) -> impl Future<Output = Result<ZclResponse<T>, Error>> + Send
    where
        T: ZclResponseType + TryFrom<Cluster, Error: Debug> + Send + Sync + 'static;
}

impl Zcl for Sender<Message> {
    async fn communicate_request<C>(
        &self,
        request: ZclRequest<C>,
    ) -> Result<ZclResponse<C::Response>, Error>
    where
        C: Command + ExpectResponse<Cluster>,
        C::Response: ZclResponseType + Send + Sync + 'static,
    {
        let (request, expected) = request.into_parts();
        enqueue::<C::Response>(self, request, expected).await
    }

    fn transmit(
        &self,
        request: DataRequest<UnsequencedFrame<Bytes>>,
    ) -> impl Future<Output = Result<(), Error>> + Send {
        let destination = request.destination();
        let (response, result) = channel();
        trace!("Sending ZCL message to {destination:?}");
        async move {
            self.send(Message::Transmit { request, response }).await?;
            result.await??.await?;
            Ok(())
        }
    }

    fn communicate_default(
        &self,
        request: DataRequest<UnsequencedFrame<Bytes>>,
    ) -> impl Future<Output = Result<(), Error>> + Send {
        let command_id = request.asdu().header().command_id();
        let request = request.map_asdu(|frame| frame.with_disable_default_response(false));

        async move {
            let response = self.communicate::<DefaultResponse>(request).await?.await?;
            validate_default_response(command_id, &response)
        }
    }

    fn communicate<T>(
        &self,
        request: DataRequest<UnsequencedFrame<Bytes>>,
    ) -> impl Future<Output = Result<ZclResponse<T>, Error>> + Send
    where
        T: ZclResponseType + TryFrom<Cluster, Error: Debug> + Send + Sync + 'static,
    {
        let expected = ResponseExpectation::for_encoded::<T>(request.asdu());
        enqueue(self, request, expected)
    }
}

impl Zcl for Coordinator {
    async fn communicate_request<C>(
        &self,
        request: ZclRequest<C>,
    ) -> Result<ZclResponse<C::Response>, Error>
    where
        C: Command + ExpectResponse<Cluster>,
        C::Response: ZclResponseType + Send + Sync + 'static,
    {
        self.zcl.communicate_request(request).await
    }

    fn transmit(
        &self,
        request: DataRequest<UnsequencedFrame<Bytes>>,
    ) -> impl Future<Output = Result<(), Error>> + Send {
        self.zcl.transmit(request)
    }

    fn communicate_default(
        &self,
        request: DataRequest<UnsequencedFrame<Bytes>>,
    ) -> impl Future<Output = Result<(), Error>> + Send {
        self.zcl.communicate_default(request)
    }

    fn communicate<T>(
        &self,
        request: DataRequest<UnsequencedFrame<Bytes>>,
    ) -> impl Future<Output = Result<ZclResponse<T>, Error>> + Send
    where
        T: ZclResponseType + TryFrom<Cluster, Error: Debug> + Send + Sync + 'static,
    {
        self.zcl.communicate(request)
    }
}

/// Queue an already encoded request with its derived or explicitly supplied response contract.
async fn enqueue<T>(
    sender: &Sender<Message>,
    request: DataRequest<UnsequencedFrame<Bytes>>,
    expected: ResponseExpectation,
) -> Result<ZclResponse<T>, Error>
where
    T: TryFrom<Cluster, Error: Debug> + Send,
{
    let header = request.asdu().header();
    if header.control().typ() == Ok(Scope::Global)
        && header.command_id() == write_attributes_no_response::Command::ID
    {
        return Err(Error::InvalidResponseType(String::from(
            "Write Attributes No Response cannot solicit a ZCL response. Use transmit.",
        )));
    }

    let (response, result) = channel();
    sender
        .send(Message::Communicate {
            request,
            expected,
            response,
        })
        .await?;
    Ok(result.await??.into())
}

fn validate_default_response(command_id: u8, response: &DefaultResponse) -> Result<(), Error> {
    if response.command_id() != command_id {
        return Err(Error::InvalidResponseType(format!(
            "Default Response names command {:#04X}, expected {command_id:#04X}",
            response.command_id()
        )));
    }
    Status::try_from(response.status()).ensure_success()
}

#[cfg(test)]
mod tests {
    use le_stream::ToLeStream;
    use zb_aps::apsde::{
        DataRequest, IndividualEndpoint, NetworkAddress, NetworkDestination, RequestDestination,
        RequestParameters,
    };
    use zb_core::endpoint::Application;
    use zb_core::{ClusterSpecific, Direction, Endpoint, ExpectResponse, Profile};
    use zb_zcl::global::default_response::DefaultResponse;
    use zb_zcl::global::read_attributes::Response;
    use zb_zcl::on_off::On;
    use zb_zcl::{Command, Directed, Scoped, Status, UnsequencedFrame};

    use super::{request_without_response, validate_default_response};
    use crate::zcl::{ResponseExpectation, ResponseMatch};
    use crate::{Error, ZclResponseType};

    const DEVICE_ID: u16 = 0x1234;
    const OTHER_COMMAND_ID: u8 = 0x02;

    #[test]
    fn response_free_request_disables_default_responses() {
        let request = request_without_response(destination(), source_endpoint(), On);

        assert!(request.asdu().header().control().disable_default_response());
    }

    #[test]
    fn encoded_write_without_response_is_only_queued_for_transmission() {
        use std::pin::pin;
        use std::task::{Context, Poll, Waker};

        use bytes::Bytes;
        use zb_zcl::global::write_attributes_no_response;
        use zb_zcl::{Scope, UnsequencedHeader};

        use super::{Zcl, request_with_ids};
        use crate::zcl::Message;

        const CHANNEL_CAPACITY: usize = 1;
        const WRITE: &[u8] = &[0x34, 0x12, 0x10, 0x01];
        let request = |scope| {
            request_with_ids(
                destination(),
                source_endpoint(),
                Profile::ZigbeeHomeAutomation.as_u16(),
                zb_core::Cluster::OnOff.as_u16(),
                UnsequencedFrame::new(
                    UnsequencedHeader::new(
                        scope,
                        Direction::ClientToServer,
                        true,
                        None,
                        write_attributes_no_response::Command::ID,
                    ),
                    Bytes::from_static(WRITE),
                ),
            )
        };
        let (sender, mut messages) = tokio::sync::mpsc::channel(CHANNEL_CAPACITY);
        let mut context = Context::from_waker(Waker::noop());

        assert!(matches!(
            pin!(sender.communicate_default(request(Scope::Global))).poll(&mut context),
            Poll::Ready(Err(Error::InvalidResponseType(_)))
        ));
        assert!(matches!(
            pin!(
                sender
                    .communicate::<write_attributes_no_response::Response>(request(Scope::Global))
            )
            .poll(&mut context),
            Poll::Ready(Err(Error::InvalidResponseType(_)))
        ));
        assert!(messages.is_empty());

        assert!(matches!(
            pin!(sender.transmit(request(Scope::Global))).poll(&mut context),
            Poll::Pending
        ));
        assert!(matches!(messages.try_recv(), Ok(Message::Transmit { .. })));

        assert!(matches!(
            pin!(sender.communicate_default(request(Scope::ClusterSpecific))).poll(&mut context),
            Poll::Pending
        ));
        assert!(matches!(
            messages.try_recv(),
            Ok(Message::Communicate { .. })
        ));
    }

    #[test]
    fn validates_a_successful_default_response() {
        let response = DefaultResponse::new(<On as Command>::ID, Status::Success.into());

        assert!(validate_default_response(<On as Command>::ID, &response).is_ok());
    }

    #[test]
    fn rejects_a_default_response_for_another_command() {
        let response = DefaultResponse::new(OTHER_COMMAND_ID, Status::Success.into());

        assert!(matches!(
            validate_default_response(<On as Command>::ID, &response),
            Err(Error::InvalidResponseType(_))
        ));
    }

    #[test]
    fn returns_an_unsuccessful_default_response_status() {
        let response = DefaultResponse::new(<On as Command>::ID, Status::Failure.into());

        assert!(matches!(
            validate_default_response(<On as Command>::ID, &response),
            Err(Error::Zcl(Ok(Status::Failure)))
        ));
    }

    #[test]
    fn communication_carries_typed_response_expectation_to_actor() {
        use std::pin::pin;
        use std::task::{Context, Poll, Waker};

        use zb_zcl::{Frame, Header, Scope};

        use super::{Zcl, request};
        use crate::zcl::Message;

        const SEQUENCE: u8 = 7;
        const CHANNEL_CAPACITY: usize = 1;
        const UNRELATED_DEFAULT: [u8; 5] = [0x18, SEQUENCE, 0x0b, 0x00, 0x00];
        const EXPECTED_DEFAULT: [u8; 5] = [0x18, SEQUENCE, 0x0b, 0x01, 0x00];
        let (sender, mut messages) = tokio::sync::mpsc::channel(CHANNEL_CAPACITY);
        let mut response = pin!(sender.communicate::<DefaultResponse>(request(
            destination(),
            source_endpoint(),
            On,
        )));
        let mut context = Context::from_waker(Waker::noop());
        assert!(matches!(
            response.as_mut().poll(&mut context),
            Poll::Pending
        ));
        let Message::Communicate { expected, .. } = messages.try_recv().unwrap() else {
            panic!("expected a ZCL communication request");
        };
        let frame = Frame::parse(
            zb_core::Cluster::OnOff.as_u16(),
            EXPECTED_DEFAULT.into_iter(),
        )
        .unwrap();
        assert!(matches!(expected.classify(&frame), ResponseMatch::Expected));
        let frame = Frame::parse(
            zb_core::Cluster::OnOff.as_u16(),
            UNRELATED_DEFAULT.into_iter(),
        )
        .unwrap();
        assert!(matches!(
            expected.classify(&frame),
            ResponseMatch::Unrelated
        ));
        let unrelated = Frame::new(
            Header::new(
                Scope::Global,
                Direction::ServerToClient,
                false,
                None,
                SEQUENCE,
                <Response as Command>::ID,
            ),
            frame.into_payload(),
        );
        assert!(matches!(
            expected.classify(&unrelated),
            ResponseMatch::Unrelated
        ));
    }

    #[test]
    fn typed_requests_accept_error_defaults_even_when_default_responses_are_disabled() {
        use std::pin::pin;
        use std::task::{Context, Poll, Waker};

        use zb_zcl::Frame;
        use zb_zcl::global::read_attributes;

        use super::{Zcl, request_with_ids};
        use crate::zcl::{Message, ResponseMatch};

        const CHANNEL_CAPACITY: usize = 1;
        const ON_OFF_ATTRIBUTE: u16 = 0;
        const FAILURE_RESPONSE: [u8; 5] = [0x18, 0x07, 0x0b, 0x00, 0x01];
        for disabled in [false, true] {
            let (sender, mut messages) = tokio::sync::mpsc::channel(CHANNEL_CAPACITY);
            let frame = UnsequencedFrame::from_command(read_attributes::Command::new(Box::new([
                ON_OFF_ATTRIBUTE,
            ])))
            .with_disable_default_response(disabled);
            let request = request_with_ids(
                destination(),
                source_endpoint(),
                Profile::ZigbeeHomeAutomation.as_u16(),
                zb_core::Cluster::OnOff.as_u16(),
                frame,
            );
            let mut response = pin!(sender.communicate::<Response>(request));
            let mut context = Context::from_waker(Waker::noop());
            assert!(matches!(
                response.as_mut().poll(&mut context),
                Poll::Pending
            ));
            let Message::Communicate {
                expected, request, ..
            } = messages.try_recv().unwrap()
            else {
                panic!("expected a ZCL communication request");
            };
            assert_eq!(
                request.asdu().header().control().disable_default_response(),
                disabled
            );
            let frame = Frame::parse(
                zb_core::Cluster::OnOff.as_u16(),
                FAILURE_RESPONSE.into_iter(),
            )
            .unwrap();
            assert_eq!(
                expected.classify(&frame),
                ResponseMatch::Rejected(Ok(Status::Failure))
            );
        }
    }

    #[test]
    fn typed_ota_commands_derive_fixed_response_contracts() {
        use std::pin::pin;
        use std::task::{Context, Poll, Waker};

        use zb_zcl::Frame;
        use zb_zcl::ota_upgrade::{
            ImageId, UpgradeComplete, UpgradeIncomplete, UpgradeIncompleteReason,
        };

        use super::{Zcl, ZclRequest};
        use crate::zcl::{Message, ResponseMatch};

        const CHANNEL_CAPACITY: usize = 1;
        const IMAGE: ImageId = ImageId::new(0x1234, 0x5678, 0x90ab_cdef);
        const CLUSTER: u16 = <UpgradeComplete as ClusterSpecific>::ID;
        const PROFILE: u16 = Profile::ZigbeeHomeAutomation.as_u16();
        const DEFAULT: [u8; 5] = [0x18, 7, 0x0b, 0x06, 0x00];
        const WRONG_DEFAULT: [u8; 5] = [0x18, 7, 0x0b, 0x07, 0x00];

        fn check<C>(command: C, classification: ResponseMatch)
        where
            C: ExpectResponse<zb_zcl::Cluster> + Command + Directed + Scoped + ToLeStream,
            C::Response: ZclResponseType + Send + Sync + 'static,
        {
            let (sender, mut messages) = tokio::sync::mpsc::channel(CHANNEL_CAPACITY);
            let request = ZclRequest::new(DataRequest::new(
                RequestParameters {
                    destination: destination(),
                    profile_id: PROFILE,
                    cluster_id: CLUSTER,
                    source_endpoint: source_endpoint(),
                },
                command,
            ));
            let mut pending = pin!(sender.communicate_request(request));
            let mut context = Context::from_waker(Waker::noop());
            assert!(matches!(pending.as_mut().poll(&mut context), Poll::Pending));
            let Message::Communicate { expected, .. } = messages.try_recv().unwrap() else {
                panic!("expected typed communication");
            };
            let default = Frame::parse(CLUSTER, DEFAULT.into_iter()).unwrap();
            let wrong = Frame::parse(CLUSTER, WRONG_DEFAULT.into_iter()).unwrap();
            assert_eq!(expected.classify(&wrong), ResponseMatch::Unrelated);
            assert_eq!(expected.classify(&default), classification);
        }
        check(
            UpgradeComplete::new(IMAGE),
            ResponseMatch::UnexpectedDefault(<UpgradeComplete as Command>::ID),
        );
        for reason in [
            UpgradeIncompleteReason::Abort,
            UpgradeIncompleteReason::InvalidImage,
            UpgradeIncompleteReason::RequireMoreImage,
        ] {
            check(
                UpgradeIncomplete::new(reason, IMAGE),
                ResponseMatch::Expected,
            );
        }
    }

    #[test]
    fn default_only_command_rejects_specific_responses() {
        use zb_zcl::groups::RemoveAllGroups;
        use zb_zcl::{Frame, Status};

        use crate::zcl::ResponseMatch;

        const GROUP_CLUSTER: u16 = <RemoveAllGroups as ClusterSpecific>::ID;
        const GROUP_DEFAULT: [u8; 5] = [0x18, 7, 0x0b, 0x04, Status::Success as u8];
        const GROUP_SPECIFIC: [u8; 6] = [0x19, 7, 0x03, 0x00, 0x01, 0x00];
        let expected = ResponseExpectation::for_request::<RemoveAllGroups>();
        assert_eq!(
            expected.classify(&Frame::parse(GROUP_CLUSTER, GROUP_DEFAULT.into_iter()).unwrap()),
            ResponseMatch::Expected
        );
        assert_eq!(
            expected.classify(&Frame::parse(GROUP_CLUSTER, GROUP_SPECIFIC.into_iter()).unwrap()),
            ResponseMatch::Unrelated
        );
    }

    #[test]
    fn typed_global_request_preserves_addressing_and_manufacturer_context() {
        use zb_aps::apsde::{DataRequest, RequestParameters};
        use zb_zcl::global::read_attributes;

        use super::ZclRequest;
        const PROFILE: u16 = 0x0104;
        const CLUSTER: u16 = 0x0006;
        const MANUFACTURER: u16 = 0x1234;
        const ON_OFF_ATTRIBUTE: u16 = 0;
        let command = read_attributes::Command::new(Box::new([ON_OFF_ATTRIBUTE]));
        let original = DataRequest::new(
            RequestParameters {
                destination: destination(),
                profile_id: PROFILE,
                cluster_id: CLUSTER,
                source_endpoint: source_endpoint(),
            },
            command,
        );
        let expected = original.clone().map_asdu(UnsequencedFrame::from_command);
        let typed = ZclRequest::new(original);
        assert_eq!(typed.as_request(), &expected);
        let typed = typed
            .with_manufacturer_code(Some(MANUFACTURER))
            .with_disable_default_response(true);
        let encoded = typed.as_request();
        assert_eq!(encoded.destination(), destination());
        assert_eq!(encoded.source_endpoint(), source_endpoint());
        assert_eq!(encoded.profile_id(), PROFILE);
        assert_eq!(encoded.cluster_id(), CLUSTER);
        assert_eq!(
            encoded.asdu().header().manufacturer_code(),
            Some(MANUFACTURER)
        );
        assert!(encoded.asdu().header().control().disable_default_response());
    }

    fn destination() -> RequestDestination {
        NetworkDestination::new(
            NetworkAddress::new(DEVICE_ID).expect("test device ID is valid"),
            source_endpoint(),
        )
        .into()
    }

    const fn source_endpoint() -> IndividualEndpoint {
        IndividualEndpoint::new(Endpoint::Application(Application::MIN))
            .expect("application endpoint is individual")
    }
}
