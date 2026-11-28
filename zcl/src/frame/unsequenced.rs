//! ZCL frames awaiting assignment of a transaction sequence number.

use le_stream::ToLeStream;

use super::{Control, Direction, Frame, Header, Scope};
use crate::storage::{CapacityError, Payload};
use crate::{Command, Directed, Scoped};

/// Failure to encode a command in an explicitly selected direction.
#[allow(
    variant_size_differences,
    reason = "capacity errors carry a usize while directions fit in one byte"
)]
#[derive(Clone, Copy, Debug, Eq, PartialEq, thiserror::Error)]
pub enum EncodeCommandError {
    /// The command does not support the requested frame direction.
    #[error("unsupported command direction: {0:?}")]
    UnsupportedDirection(Direction),

    /// The encoded command exceeds the bounded payload capacity.
    #[error(transparent)]
    Capacity(#[from] CapacityError),
}

/// A ZCL header awaiting assignment of its transaction sequence number.
///
/// This type has no wire representation. Consume it with [`Self::into_header`] when the sender
/// assigns the transaction sequence number.
#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
pub struct UnsequencedHeader {
    control: Control,
    manufacturer_code: Option<u16>,
    command_id: u8,
}

impl UnsequencedHeader {
    /// Create an unsequenced ZCL header.
    #[must_use]
    pub fn new(
        scope: Scope,
        direction: Direction,
        disable_default_response: bool,
        manufacturer_code: Option<u16>,
        command_id: u8,
    ) -> Self {
        Self {
            control: Control::new(
                scope,
                manufacturer_code.is_some(),
                direction,
                disable_default_response,
            ),
            manufacturer_code,
            command_id,
        }
    }

    /// Return the control flags.
    #[must_use]
    pub const fn control(self) -> Control {
        self.control
    }

    /// Return the manufacturer code.
    #[must_use]
    pub const fn manufacturer_code(self) -> Option<u16> {
        self.manufacturer_code
    }

    /// Set whether the default response is disabled.
    pub fn set_disable_default_response(&mut self, disabled: bool) {
        self.control
            .set(Control::DISABLE_DEFAULT_RESPONSE, disabled);
    }

    /// Return the command ID.
    #[must_use]
    pub const fn command_id(self) -> u8 {
        self.command_id
    }

    /// Assign a transaction sequence number and create a complete ZCL header.
    #[must_use]
    pub const fn into_header(self, sequence_number: u8) -> Header {
        Header::from_parts(
            self.control,
            self.manufacturer_code,
            sequence_number,
            self.command_id,
        )
    }
}

/// A ZCL frame awaiting assignment of its transaction sequence number.
///
/// This type deliberately does not implement little-endian stream serialization. Consume it with
/// [`Self::into_frame`] before encoding it for transmission.
#[derive(Clone, Debug, Eq, Hash, PartialEq)]
pub struct UnsequencedFrame<T> {
    header: UnsequencedHeader,
    payload: T,
}

impl<T> UnsequencedFrame<T> {
    /// Create an unsequenced ZCL frame from its header and payload.
    #[must_use]
    pub const fn new(header: UnsequencedHeader, payload: T) -> Self {
        Self { header, payload }
    }

    /// Return the unsequenced header.
    #[must_use]
    pub const fn header(&self) -> UnsequencedHeader {
        self.header
    }

    /// Return a reference to the payload.
    #[must_use]
    pub const fn payload(&self) -> &T {
        &self.payload
    }

    /// Consume the frame and return its payload.
    #[must_use]
    pub fn into_payload(self) -> T {
        self.payload
    }

    /// Consume the frame and return its header and payload.
    #[must_use]
    pub fn into_parts(self) -> (UnsequencedHeader, T) {
        (self.header, self.payload)
    }

    /// Override whether the frame disables the default response.
    #[must_use]
    pub fn with_disable_default_response(mut self, disabled: bool) -> Self {
        self.header.set_disable_default_response(disabled);
        self
    }

    /// Transform the payload while preserving the unsequenced ZCL header.
    #[must_use]
    pub fn map_payload<U, F>(self, map: F) -> UnsequencedFrame<U>
    where
        F: FnOnce(T) -> U,
    {
        UnsequencedFrame {
            header: self.header,
            payload: map(self.payload),
        }
    }

    /// Assign a transaction sequence number and create a complete ZCL frame.
    #[must_use]
    pub fn into_frame(self, sequence_number: u8) -> Frame<T> {
        Frame::new(self.header.into_header(sequence_number), self.payload)
    }
}

impl UnsequencedFrame<Payload> {
    /// Serialize a command, rejecting payloads beyond the configured capacity.
    ///
    /// # Errors
    /// Returns a capacity error when the serialized command is too large.
    pub fn try_from_command<T>(command: T) -> Result<Self, CapacityError>
    where
        T: Command + Directed + Scoped + ToLeStream,
    {
        Self::encode_command(command, T::DIRECTION)
    }

    /// Serialize a command in an explicit frame direction.
    ///
    /// Use this for bidirectional commands, such as reading an attribute hosted
    /// by the client or replying to a server-to-client Configure Reporting command.
    ///
    /// # Errors
    /// Returns an error if the command does not support the direction or its payload is too large.
    pub fn try_from_command_in_direction<T>(
        command: T,
        direction: Direction,
    ) -> Result<Self, EncodeCommandError>
    where
        T: Command + Scoped + ToLeStream,
    {
        if !T::PARSE_DIRECTION.accepts(direction) {
            return Err(EncodeCommandError::UnsupportedDirection(direction));
        }
        Ok(Self::encode_command(command, direction)?)
    }

    #[cfg_attr(
        feature = "alloc",
        expect(
            clippy::unnecessary_wraps,
            reason = "encoding can exhaust capacity in bounded builds"
        )
    )]
    fn encode_command<T>(command: T, direction: Direction) -> Result<Self, CapacityError>
    where
        T: Command + Scoped + ToLeStream,
    {
        #[cfg(feature = "alloc")]
        let payload = command.to_le_stream().collect();
        #[cfg(not(feature = "alloc"))]
        let payload = Payload::try_from_iter(command.to_le_stream())?;
        Ok(Self::new(
            UnsequencedHeader::new(
                T::SCOPE,
                direction,
                T::DISABLE_DEFAULT_RESPONSE,
                T::MANUFACTURER_CODE,
                <T as Command>::ID,
            ),
            payload,
        ))
    }

    /// Convert a typed command into an unsequenced ZCL frame.
    #[must_use]
    #[cfg(feature = "alloc")]
    pub fn from_command<T>(command: T) -> Self
    where
        T: Command + Directed + Scoped + ToLeStream,
    {
        Self::new(
            UnsequencedHeader::new(
                T::SCOPE,
                T::DIRECTION,
                T::DISABLE_DEFAULT_RESPONSE,
                T::MANUFACTURER_CODE,
                <T as Command>::ID,
            ),
            command.to_le_stream().collect(),
        )
    }
}

#[cfg(test)]
mod tests {

    use le_stream::FromLeStream;

    use super::{Direction, Scope, UnsequencedFrame, UnsequencedHeader};
    use crate::Command;
    use crate::on_off::On;
    use crate::storage::Payload;

    const COMMAND_ID: u8 = 1;
    const MANUFACTURER_CODE: u16 = 0x1234;
    const SEQUENCE_NUMBER: u8 = 42;

    #[test]
    fn assigns_sequence_number_when_consumed() {
        let frame = UnsequencedFrame::new(
            UnsequencedHeader::new(
                Scope::ClusterSpecific,
                Direction::ServerToClient,
                true,
                Some(MANUFACTURER_CODE),
                COMMAND_ID,
            ),
            Payload::new(),
        )
        .into_frame(SEQUENCE_NUMBER);

        assert_eq!(frame.header().seq(), SEQUENCE_NUMBER);
        assert_eq!(frame.header().manufacturer_code(), Some(MANUFACTURER_CODE));
        assert_eq!(frame.header().command_id(), COMMAND_ID);
        assert_eq!(frame.header().control().typ(), Ok(Scope::ClusterSpecific));
        assert_eq!(
            frame.header().control().direction(),
            Direction::ServerToClient
        );
        assert!(frame.header().control().disable_default_response());
    }

    #[test]
    fn overrides_default_response_before_sequence_assignment() {
        let frame = UnsequencedFrame::new(
            UnsequencedHeader::new(
                Scope::Global,
                Direction::ClientToServer,
                true,
                None,
                COMMAND_ID,
            ),
            Payload::new(),
        )
        .with_disable_default_response(false)
        .into_frame(SEQUENCE_NUMBER);

        assert!(!frame.header().control().disable_default_response());
    }

    #[test]
    fn encodes_the_reply_to_a_server_to_client_reporting_request() {
        use le_stream::ToLeStream;

        use crate::Frame;
        use crate::global::configure_reporting::{Receive, Response};

        const CLUSTER: u16 = 0x0006;
        const REQUEST: [u8; 8] = [0x08, SEQUENCE_NUMBER, 0x06, 1, 6, 0, 60, 0];
        const RESPONSE: [u8; 4] = [0x10, SEQUENCE_NUMBER, 0x07, 0];
        let request = Frame::parse(CLUSTER, REQUEST.into_iter()).unwrap();
        assert!(Receive::try_from(request.into_payload()).is_ok());
        let response = Response::from_statuses(crate::storage::test_records([]));
        let encoded =
            UnsequencedFrame::try_from_command_in_direction(response, Direction::ClientToServer)
                .unwrap()
                .with_disable_default_response(true)
                .into_frame(SEQUENCE_NUMBER);
        assert!(encoded.to_le_stream().eq(RESPONSE));
        let decoded = Frame::parse(CLUSTER, RESPONSE.into_iter()).unwrap();
        assert!(
            Response::try_from(decoded.into_payload())
                .unwrap()
                .is_success()
        );
        assert_eq!(
            UnsequencedFrame::try_from_command_in_direction(On, Direction::ServerToClient),
            Err(super::EncodeCommandError::UnsupportedDirection(
                Direction::ServerToClient
            ))
        );
    }

    #[test]
    fn constructs_an_unsequenced_frame_from_a_typed_command() {
        let frame = UnsequencedFrame::try_from_command(On).expect("command fits");

        assert_eq!(frame.header().command_id(), <On as Command>::ID);
        assert_eq!(
            On::from_le_stream(frame.payload().clone().into_iter()),
            Some(On)
        );
    }
}
