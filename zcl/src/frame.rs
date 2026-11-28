//! ZCL frame representation.

use le_stream::{FromLeStream, ToLeStream};
use zb_aps::{Data, Payload};

pub use self::header::{Control, Direction, Header, Scope};
pub use self::name_decoder::NameDecoder;
pub(crate) use self::name_decoder::{MAX_NAME_CHARACTERS, NameValidation};
pub use self::parse_frame_error::ParseFrameError;
pub use self::unsequenced::{EncodeCommandError, UnsequencedFrame, UnsequencedHeader};
use crate::Cluster;

mod header;
mod name_decoder;
mod parse_frame_error;
mod unsequenced;

/// A ZCL frame.
#[derive(Clone, Debug, Eq, Hash, PartialEq, FromLeStream, ToLeStream)]
pub struct Frame<T> {
    header: Header,
    payload: T,
}

impl<T> Frame<T> {
    /// Create a ZCL frame from a header and its payload.
    #[must_use]
    pub const fn new(header: Header, payload: T) -> Self {
        Self { header, payload }
    }

    /// Return a reference to the header.
    #[must_use]
    pub const fn header(&self) -> Header {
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
    pub fn into_parts(self) -> (Header, T) {
        (self.header, self.payload)
    }

    /// Override whether the frame disables the default response.
    #[must_use]
    pub fn with_disable_default_response(mut self, disabled: bool) -> Self {
        self.header.set_disable_default_response(disabled);
        self
    }

    /// Transform the payload while preserving the ZCL header.
    #[must_use]
    pub fn map_payload<U, F>(self, map: F) -> Frame<U>
    where
        F: FnOnce(T) -> U,
    {
        Frame {
            header: self.header,
            payload: map(self.payload),
        }
    }
}

/// A parsed ZCL frame.
impl Frame<Cluster> {
    /// Parse a ZCL frame from a little-endian byte stream using UTF-8 for group and scene names.
    ///
    /// Use [`Self::parse_with_encoded_names`] if the peer declares a different character set.
    ///
    /// # Errors
    ///
    /// Returns [`ParseFrameError`] if the frame cannot be parsed.
    pub fn parse<T>(cluster_id: u16, bytes: T) -> Result<Self, ParseFrameError>
    where
        T: Iterator<Item = u8>,
    {
        Self::parse_names(cluster_id, bytes, NameValidation::Utf8)
    }

    /// Parses a frame using the peer's declared character set for group and scene names.
    ///
    /// Names retain their original octets after validation.
    ///
    /// # Errors
    /// Returns an error for an invalid frame or a name outside the 16-character limit.
    pub fn parse_with_name_decoder<T>(
        cluster_id: u16,
        bytes: T,
        decoder: &dyn NameDecoder,
    ) -> Result<Self, ParseFrameError>
    where
        T: Iterator<Item = u8>,
    {
        Self::parse_names(cluster_id, bytes, NameValidation::Peer(decoder))
    }

    /// Parse a ZCL frame preserving names in the peer's declared character set.
    ///
    /// The caller decodes group and scene name octets and checks the character limit.
    ///
    /// # Errors
    /// Returns [`ParseFrameError`] if the frame cannot be parsed.
    pub fn parse_with_encoded_names<T>(cluster_id: u16, bytes: T) -> Result<Self, ParseFrameError>
    where
        T: Iterator<Item = u8>,
    {
        Self::parse_names(cluster_id, bytes, NameValidation::Encoded)
    }

    /// Converts an APS frame using the peer's declared name encoding.
    ///
    /// # Errors
    /// Returns an error for an invalid frame or a name outside the 16-character limit.
    pub fn try_from_aps_with_name_decoder(
        frame: Data<Payload>,
        decoder: &dyn NameDecoder,
    ) -> Result<Self, ParseFrameError> {
        let (header, payload) = frame.into_parts();
        Self::parse_with_name_decoder(header.cluster_id(), payload.into_iter(), decoder)
    }

    fn parse_names<T>(
        cluster_id: u16,
        mut bytes: T,
        names: NameValidation<'_>,
    ) -> Result<Self, ParseFrameError>
    where
        T: Iterator<Item = u8>,
    {
        let header = Header::from_le_stream(&mut bytes).ok_or(ParseFrameError::MissingHeader)?;
        let payload = Cluster::parse_zcl_cluster(cluster_id, header, bytes, names)?;
        Ok(Self { header, payload })
    }
}

impl TryFrom<Data<Payload>> for Frame<Cluster> {
    type Error = ParseFrameError;

    fn try_from(frame: Data<Payload>) -> Result<Self, Self::Error> {
        let (header, payload) = frame.into_parts();
        Self::parse(header.cluster_id(), payload.into_iter())
    }
}

#[cfg(test)]
mod tests {

    use zb_aps::Payload;

    use super::{Direction, Frame, Header, Scope};

    const SEQUENCE_NUMBER: u8 = 42;
    const COMMAND_ID: u8 = 1;

    #[test]
    fn manufacturer_specific_command_does_not_match_a_standard_command_id() {
        const ON_OFF_CLUSTER: u16 = 0x0006;

        assert!(Frame::parse(ON_OFF_CLUSTER, [0x01, 0x42, 0x01].into_iter()).is_ok());
        assert_eq!(
            Frame::parse(ON_OFF_CLUSTER, [0x05, 0x34, 0x12, 0x42, 0x01].into_iter()),
            Err(crate::ParseFrameError::InvalidCommandId(0x01)),
        );
        let read = Frame::parse(
            ON_OFF_CLUSTER,
            [0x04, 0x34, 0x12, 0x42, 0x00, 0x00, 0x00].into_iter(),
        )
        .unwrap();
        assert_eq!(read.header().manufacturer_code(), Some(0x1234));
    }

    #[test]
    fn overrides_default_response_flag() {
        let frame = Frame::new(
            Header::new(
                Scope::Global,
                Direction::ClientToServer,
                true,
                None,
                SEQUENCE_NUMBER,
                COMMAND_ID,
            ),
            Payload::new(),
        )
        .with_disable_default_response(false);

        assert!(!frame.header().control().disable_default_response());
    }
}
