use std::any::type_name;
use std::fmt::{Debug, Formatter, Result as FmtResult};
use std::marker::PhantomData;

use bytes::Bytes;
use le_stream::FromLeStream;
use zb_core::{Cluster as ClusterId, Direction, ExpectResponse};
use zb_zcl::global::default_response::DefaultResponse;
use zb_zcl::global::{read_attributes, read_attributes_structured, read_reporting_configuration};
use zb_zcl::{
    Cluster, Command, Frame, Header, Scope, Status, UnsequencedFrame, ZclResponseType, global,
    groups,
};

type ReportingRecordKey = (u8, u16);

/// Erased response contract retained with pending and quarantined ZCL transactions.
///
/// A boxed adapter retains the response type's matching behavior together with the request
/// command identity. The response type determines whether a Default Response is accepted.
#[derive(Debug)]
pub struct ResponseExpectation {
    contract: Box<dyn ResponseContract>,
    request_payload: Option<RequestPayload>,
}

/// Payload identity needed to correlate selected requests.
#[derive(Debug)]
enum RequestPayload {
    ReadAttributes(Option<Box<[u16]>>),

    ReadReportingConfiguration(Vec<ReportingRecordKey>),

    GroupId {
        command_id: u8,
        expected: Option<u16>,
    },
}

/// Object-safe classification shared by typed and encoded response contracts.
trait ResponseContract
where
    Self: Debug + Send + Sync,
{
    /// Classify a frame without consuming the contract needed for subsequent or late replies.
    fn classify(&self, frame: &Frame<Cluster>) -> ResponseMatch;
}

/// Response type adapter retaining a request's command identity.
struct ResponseTypeContract<T> {
    response: PhantomData<T>,
    request_command_id: u8,
}

impl<T> Debug for ResponseTypeContract<T> {
    fn fmt(&self, formatter: &mut Formatter<'_>) -> FmtResult {
        formatter
            .debug_struct("ResponseTypeContract")
            .field("response", &type_name::<T>())
            .field("request_command_id", &self.request_command_id)
            .finish()
    }
}

impl<T> ResponseContract for ResponseTypeContract<T>
where
    T: ZclResponseType + Send + Sync,
{
    fn classify(&self, frame: &Frame<Cluster>) -> ResponseMatch {
        classify_response::<T>(frame, self.request_command_id)
    }
}

/// Outcome of matching a frame against a transaction's response type.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum ResponseMatch {
    /// Deliver the frame through the caller's typed response conversion.
    Expected,

    /// Fail the transaction with the device's status, preserving unknown values.
    Rejected(Result<Status, u8>),

    /// A successful Default Response cannot supply the required command-specific result.
    UnexpectedDefault(u8),

    /// Route the frame normally without changing the transaction.
    Unrelated,
}

impl ResponseExpectation {
    /// Erase a request type's fixed response contract for storage in the actor registry.
    pub(crate) fn for_request<C>() -> Self
    where
        C: Command + ExpectResponse<Cluster>,
        C::Response: ZclResponseType + Send + Sync + 'static,
    {
        Self {
            contract: Box::new(ResponseTypeContract::<C::Response> {
                response: PhantomData,
                request_command_id: C::ID,
            }),
            request_payload: None,
        }
    }

    /// Build a raw contract, taking the original command ID from the encoded frame.
    ///
    /// The caller is responsible for selecting the appropriate response type.
    pub(crate) fn for_encoded<T>(request: &UnsequencedFrame<Bytes>) -> Self
    where
        T: ZclResponseType + Send + Sync + 'static,
    {
        Self {
            contract: Box::new(ResponseTypeContract::<T> {
                response: PhantomData,
                request_command_id: request.header().command_id(),
            }),
            request_payload: None,
        }
    }

    /// Retain the payload identifiers needed to match a command's response.
    pub(in crate::zcl) fn with_request_payload(
        mut self,
        request: &UnsequencedFrame<Bytes>,
        cluster_id: u16,
    ) -> Self {
        let header = request.header();
        let bytes = request.payload().iter().copied();
        // Malformed raw requests can still receive a Default Response.
        self.request_payload = match (header.control().typ(), header.command_id()) {
            (Ok(Scope::Global), read_attributes::Command::ID) => {
                Some(RequestPayload::ReadAttributes(
                    read_attributes::Command::from_le_stream(bytes)
                        .map(|command| Box::from(command.attribute_ids())),
                ))
            }
            (Ok(Scope::Global), read_attributes_structured::Command::ID) => {
                Some(RequestPayload::ReadAttributes(
                    read_attributes_structured::Command::from_le_stream(bytes).map(|command| {
                        command
                            .records()
                            .iter()
                            .map(read_attributes_structured::Record::attribute_id)
                            .collect()
                    }),
                ))
            }
            (Ok(Scope::Global), read_reporting_configuration::Command::ID) => {
                let records = read_reporting_configuration::Command::from_le_stream(bytes);
                Some(RequestPayload::ReadReportingConfiguration(
                    records.map_or_else(Vec::new, |command| {
                        sorted_reporting_keys(
                            command
                                .records()
                                .iter()
                                .map(|record| (record.direction(), record.attribute_id())),
                        )
                    }),
                ))
            }
            (
                Ok(Scope::ClusterSpecific),
                command_id @ (groups::AddGroup::ID
                | groups::ViewGroup::ID
                | groups::RemoveGroup::ID),
            ) if cluster_id == ClusterId::Groups.as_u16()
                && header.control().direction() == Direction::ClientToServer
                && header.manufacturer_code().is_none() =>
            {
                // The reply echoes the raw ID even when the requested ID is invalid.
                Some(RequestPayload::GroupId {
                    command_id,
                    expected: u16::from_le_stream(bytes),
                })
            }
            _ => None,
        };
        self
    }

    /// Classify a response using the stored request contract.
    pub(crate) fn classify(&self, frame: &Frame<Cluster>) -> ResponseMatch {
        let classification = self.contract.classify(frame);
        if classification != ResponseMatch::Expected {
            return classification;
        }

        let payload_matches = match (&self.request_payload, frame.payload()) {
            (
                Some(RequestPayload::ReadAttributes(expected)),
                Cluster::Global(global::Command::ReadAttributesResponse(response)),
            ) => expected.as_ref().is_some_and(|ids| {
                // A peer may stop after any record if the next record cannot fit.
                response
                    .records()
                    .iter()
                    .map(read_attributes::ReadAttributesStatus::attribute_id)
                    .eq(ids.iter().copied().take(response.records().len()))
            }),
            (
                Some(RequestPayload::ReadReportingConfiguration(expected)),
                Cluster::Global(global::Command::ReadReportingConfigurationResponse(response)),
            ) => {
                response.records().len() == expected.len()
                    && sorted_reporting_keys(
                        response
                            .records()
                            .iter()
                            .map(|record| (record.direction(), record.attribute_id())),
                    ) == *expected
            }
            (
                Some(RequestPayload::GroupId {
                    command_id,
                    expected,
                }),
                Cluster::Groups(reply),
            ) => match (*command_id, reply) {
                (groups::AddGroup::ID, groups::Command::AddGroupResponse(reply)) => {
                    *expected == Some(reply.group_id().into_inner())
                }
                (groups::ViewGroup::ID, groups::Command::ViewGroupResponse(reply)) => {
                    *expected == Some(reply.group_id().into_inner())
                }
                (groups::RemoveGroup::ID, groups::Command::RemoveGroupResponse(reply)) => {
                    *expected == Some(reply.group_id().into_inner())
                }
                _ => true,
            },
            _ => true,
        };
        if payload_matches {
            ResponseMatch::Expected
        } else {
            ResponseMatch::Unrelated
        }
    }
}

fn sorted_reporting_keys<I>(records: I) -> Vec<ReportingRecordKey>
where
    I: Iterator<Item = ReportingRecordKey>,
{
    let mut keys: Vec<_> = records.collect();
    keys.sort_unstable();
    keys
}

/// Match the expected response type while handling unaccepted Default Responses as errors.
fn classify_response<T>(frame: &Frame<Cluster>, request_command_id: u8) -> ResponseMatch
where
    T: ZclResponseType,
{
    if let Cluster::Global(global::Command::DefaultResponse(response)) = frame.payload() {
        return classify_default::<T>(frame.header(), response, request_command_id);
    }
    if T::matches_response(frame.header()) {
        ResponseMatch::Expected
    } else {
        ResponseMatch::Unrelated
    }
}

/// Validate the original command before testing whether the response type accepts defaults.
fn classify_default<T>(
    header: Header,
    response: &DefaultResponse,
    request_command_id: u8,
) -> ResponseMatch
where
    T: ZclResponseType,
{
    if !DefaultResponse::matches_response(header) || response.command_id() != request_command_id {
        return ResponseMatch::Unrelated;
    }
    if T::matches_response(header) {
        return ResponseMatch::Expected;
    }
    let status = Status::try_from(response.status());
    if status == Ok(Status::Success) {
        ResponseMatch::UnexpectedDefault(request_command_id)
    } else {
        ResponseMatch::Rejected(status)
    }
}

#[cfg(test)]
mod tests {
    use bytes::Bytes;
    use zb_core::{Direction, ExpectResponse};
    use zb_zcl::global::default_response::DefaultResponse;
    use zb_zcl::global::discover_commands_generated::{ClientCommand, Command as ServerCommand};
    use zb_zcl::global::read_attributes::{self, Response};
    use zb_zcl::{
        Command, MaybeDefault, Scope, Scoped, Status, UnsequencedFrame, UnsequencedHeader,
    };

    use super::{Cluster, Frame, Header, ResponseExpectation, ResponseMatch, ZclResponseType};

    const SEQUENCE: u8 = 7;

    type ReadOrDefault = MaybeDefault<Response>;

    struct ReadOrDefaultRequest;

    impl Command for ReadOrDefaultRequest {
        const ID: u8 = <read_attributes::Command as Command>::ID;
    }

    impl ExpectResponse<Cluster> for ReadOrDefaultRequest {
        type Response = ReadOrDefault;
    }

    #[test]
    fn response_header_requires_scope_and_command_id() {
        let header = Header::new(
            Scope::ClusterSpecific,
            Direction::ServerToClient,
            false,
            None,
            SEQUENCE,
            <Response as Command>::ID,
        );
        assert!(!Response::matches_response(header));
        let header = Header::new(
            <Response as Scoped>::SCOPE,
            Direction::ServerToClient,
            false,
            None,
            SEQUENCE,
            <Response as Command>::ID,
        );
        assert!(Response::matches_response(header));
    }

    #[test]
    fn multiple_response_forms_still_validate_default_response_identity() {
        const CLUSTER_ID: u16 = 0x0006;
        const READ: [u8; 8] = [0x18, SEQUENCE, 0x01, 0x00, 0x00, 0x00, 0x10, 0x01];
        const DEFAULT: [u8; 5] = [0x18, SEQUENCE, 0x0b, 0x00, 0x86];
        const UNRELATED: [u8; 5] = [0x18, SEQUENCE, 0x0b, 0x01, 0x86];
        for expected in [
            ResponseExpectation::for_encoded::<ReadOrDefault>(&encoded_request(
                <read_attributes::Command as Command>::ID,
            )),
            ResponseExpectation::for_request::<ReadOrDefaultRequest>(),
        ] {
            for bytes in [READ.as_slice(), DEFAULT.as_slice()] {
                let frame = Frame::<Cluster>::parse(CLUSTER_ID, bytes.iter().copied()).unwrap();
                assert_eq!(expected.classify(&frame), ResponseMatch::Expected);
            }
            let unrelated = Frame::parse(CLUSTER_ID, UNRELATED.into_iter()).unwrap();
            assert_eq!(expected.classify(&unrelated), ResponseMatch::Unrelated);
        }
    }

    #[test]
    fn explicitly_accepted_default_responses_remain_typed_for_every_status() {
        const CLUSTER_ID: u16 = 0x0006;
        const REQUEST_ID: u8 = <read_attributes::Command as Command>::ID;
        const DEFAULT_ID: u8 = <DefaultResponse as Command>::ID;
        const FRAME_CONTROL: u8 = 0x18;
        const UNKNOWN_STATUS: u8 = 0xff;
        for status in [Status::Success as u8, Status::Failure as u8, UNKNOWN_STATUS] {
            let frame = Frame::parse(
                CLUSTER_ID,
                [FRAME_CONTROL, SEQUENCE, DEFAULT_ID, REQUEST_ID, status].into_iter(),
            )
            .unwrap();
            assert_eq!(
                ResponseExpectation::for_encoded::<DefaultResponse>(&encoded_request(REQUEST_ID),)
                    .classify(&frame),
                ResponseMatch::Expected
            );
            assert_eq!(
                ResponseExpectation::for_encoded::<ReadOrDefault>(&encoded_request(REQUEST_ID),)
                    .classify(&frame),
                ResponseMatch::Expected
            );
        }
    }
    #[test]
    fn typed_read_contract_matches_specific_reply_and_terminates_on_defaults() {
        const CLUSTER_ID: u16 = 0x0006;
        const READ: [u8; 8] = [0x18, SEQUENCE, 0x01, 0x00, 0x00, 0x00, 0x10, 0x01];
        const REPORT: [u8; 7] = [0x18, SEQUENCE, 0x0a, 0x00, 0x00, 0x10, 0x01];
        const UNKNOWN: u8 = 0xff;
        const DEFAULT_ID: u8 = <DefaultResponse as Command>::ID;
        const REQUEST_ID: u8 = <read_attributes::Command as Command>::ID;
        const FRAME_CONTROL: u8 = 0x18;
        let expectation = ResponseExpectation::for_request::<read_attributes::Command>();
        assert_eq!(
            expectation.classify(&Frame::parse(CLUSTER_ID, READ.into_iter()).unwrap()),
            ResponseMatch::Expected
        );
        assert_eq!(
            expectation.classify(&Frame::parse(CLUSTER_ID, REPORT.into_iter()).unwrap()),
            ResponseMatch::Unrelated
        );
        for (status, expected) in [
            (
                Status::Success as u8,
                ResponseMatch::UnexpectedDefault(REQUEST_ID),
            ),
            (
                Status::Failure as u8,
                ResponseMatch::Rejected(Ok(Status::Failure)),
            ),
            (UNKNOWN, ResponseMatch::Rejected(Err(UNKNOWN))),
        ] {
            let frame = Frame::parse(
                CLUSTER_ID,
                [FRAME_CONTROL, SEQUENCE, DEFAULT_ID, REQUEST_ID, status].into_iter(),
            )
            .unwrap();
            assert_eq!(expectation.classify(&frame), expected);
        }
    }

    #[test]
    fn concrete_response_requires_the_specific_response() {
        use zb_zcl::identify::IdentifyQuery;

        const CLUSTER_ID: u16 = 0x0003;
        const RESPONSE: [u8; 5] = [0x19, SEQUENCE, 0x00, 0x0a, 0x00];
        const REQUEST_ID: u8 = <IdentifyQuery as Command>::ID;
        const DEFAULT: [u8; 5] = [0x18, SEQUENCE, 0x0b, REQUEST_ID, 0x00];
        let expectation = ResponseExpectation::for_request::<IdentifyQuery>();

        assert_eq!(
            expectation.classify(&Frame::parse(CLUSTER_ID, RESPONSE.into_iter()).unwrap()),
            ResponseMatch::Expected
        );
        assert_eq!(
            expectation.classify(&Frame::parse(CLUSTER_ID, DEFAULT.into_iter()).unwrap()),
            ResponseMatch::UnexpectedDefault(REQUEST_ID)
        );
    }

    #[test]
    fn malformed_read_attributes_request_only_matches_the_default_error() {
        const CLUSTER_ID: u16 = 0x0006;
        const EMPTY_REPLY: [u8; 3] = [0x18, SEQUENCE, 0x01];
        const DEFAULT_ID: u8 = DefaultResponse::ID;
        const FRAME_CONTROL: u8 = 0x18;
        const MALFORMED_COMMAND: u8 = Status::MalformedCommand as u8;
        const WRITE_SELECTOR: &[u8] = &[0x34, 0x12, 0x10];

        for request in [
            encoded_request(read_attributes::Command::ID),
            encoded_request(zb_zcl::global::read_attributes_structured::Command::ID)
                .map_payload(|_| Bytes::from_static(WRITE_SELECTOR)),
        ] {
            let expectation = ResponseExpectation::for_encoded::<ReadOrDefault>(&request)
                .with_request_payload(&request, CLUSTER_ID);
            let reply = Frame::parse(CLUSTER_ID, EMPTY_REPLY.into_iter()).unwrap();
            assert_eq!(expectation.classify(&reply), ResponseMatch::Unrelated);
            let default = Frame::parse(
                CLUSTER_ID,
                [
                    FRAME_CONTROL,
                    SEQUENCE,
                    DEFAULT_ID,
                    request.header().command_id(),
                    MALFORMED_COMMAND,
                ]
                .into_iter(),
            )
            .unwrap();
            assert_eq!(expectation.classify(&default), ResponseMatch::Expected);
        }
    }

    #[test]
    fn malformed_reporting_configuration_request_can_receive_a_default_error() {
        use zb_zcl::global::read_reporting_configuration::{Command as ReadReporting, Response};

        const CLUSTER_ID: u16 = 0x0006;
        const REQUEST_ID: u8 = ReadReporting::ID;
        const STATUS_REPLY: [u8; 7] = [0x18, SEQUENCE, 0x09, 0x86, 0, 0x34, 0x12];
        const DEFAULT_REPLY: [u8; 5] = [0x18, SEQUENCE, 0x0b, REQUEST_ID, 0x80];

        let request = encoded_request(REQUEST_ID);
        let expectation = ResponseExpectation::for_encoded::<MaybeDefault<Response>>(&request)
            .with_request_payload(&request, CLUSTER_ID);
        let reply = Frame::parse(CLUSTER_ID, STATUS_REPLY.into_iter()).unwrap();
        assert_eq!(expectation.classify(&reply), ResponseMatch::Unrelated);
        let default = Frame::parse(CLUSTER_ID, DEFAULT_REPLY.into_iter()).unwrap();
        assert_eq!(expectation.classify(&default), ResponseMatch::Expected);
    }

    #[test]
    fn encoded_group_error_matches_the_raw_group_id() {
        use zb_core::Cluster as ClusterId;
        use zb_zcl::groups::{AddGroup, AddGroupResponse};

        const GROUPS: u16 = ClusterId::Groups.as_u16();
        const RAW_PAYLOAD: &[u8] = &[0xf8, 0xff, 1, 0xe9];
        const REPLY_CONTROL: u8 = 0x09;
        const DEFAULT_CONTROL: u8 = 0x18;
        const STATUS: u8 = Status::InvalidValue as u8;
        let request = UnsequencedFrame::new(
            UnsequencedHeader::new(
                Scope::ClusterSpecific,
                Direction::ClientToServer,
                false,
                None,
                AddGroup::ID,
            ),
            Bytes::from_static(RAW_PAYLOAD),
        );
        let expected = ResponseExpectation::for_encoded::<MaybeDefault<AddGroupResponse>>(&request)
            .with_request_payload(&request, GROUPS);
        for (id, result) in [
            ([0xf8, 0xff], ResponseMatch::Expected),
            ([0xf7, 0xff], ResponseMatch::Unrelated),
        ] {
            let reply = Frame::parse(
                GROUPS,
                [REPLY_CONTROL, SEQUENCE, AddGroupResponse::ID, STATUS]
                    .into_iter()
                    .chain(id),
            )
            .unwrap();
            assert_eq!(expected.classify(&reply), result);
        }
        let default = Frame::parse(
            GROUPS,
            [
                DEFAULT_CONTROL,
                SEQUENCE,
                DefaultResponse::ID,
                AddGroup::ID,
                STATUS,
            ]
            .into_iter(),
        )
        .unwrap();
        assert_eq!(expected.classify(&default), ResponseMatch::Expected);
    }

    #[test]
    fn discovers_generated_commands_on_the_requested_cluster_side() {
        const CLUSTER_ID: u16 = 0x0006;
        const CLIENT: [u8; 5] = [0x10, SEQUENCE, 0x14, 0x01, 0x00];
        const SERVER: [u8; 5] = [0x18, SEQUENCE, 0x14, 0x01, 0x00];
        let client = Frame::parse(CLUSTER_ID, CLIENT.into_iter()).unwrap();
        let server = Frame::parse(CLUSTER_ID, SERVER.into_iter()).unwrap();
        let client_request = ResponseExpectation::for_request::<ClientCommand>();
        let server_request = ResponseExpectation::for_request::<ServerCommand>();

        assert_eq!(client_request.classify(&client), ResponseMatch::Expected);
        assert_eq!(client_request.classify(&server), ResponseMatch::Unrelated);
        assert_eq!(server_request.classify(&server), ResponseMatch::Expected);
        assert_eq!(server_request.classify(&client), ResponseMatch::Unrelated);
    }

    fn encoded_request(command_id: u8) -> UnsequencedFrame<Bytes> {
        UnsequencedFrame::new(
            UnsequencedHeader::new(
                Scope::Global,
                Direction::ClientToServer,
                false,
                None,
                command_id,
            ),
            Bytes::new(),
        )
    }
}
