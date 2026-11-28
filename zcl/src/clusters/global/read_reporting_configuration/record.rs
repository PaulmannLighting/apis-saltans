use le_stream::{FromLeStream, ToLeStream};

use super::super::configure_reporting::ReportingDirection;

const SEND: u8 = ReportingDirection::Send as u8;
const RECEIVE: u8 = ReportingDirection::Receive as u8;

/// Attribute record of a Read Reporting Configuration command.
#[cfg_attr(
    feature = "serde",
    derive(serde::Serialize, serde::Deserialize),
    serde(try_from = "RecordFields")
)]
#[derive(Clone, Copy, Debug, Eq, Hash, Ord, PartialEq, PartialOrd, ToLeStream)]
pub struct Record {
    direction: u8,
    attribute_id: u16,
}

#[cfg(feature = "serde")]
#[derive(serde::Deserialize)]
#[serde(rename = "Record")]
struct RecordFields {
    direction: u8,
    attribute_id: u16,
}

impl Record {
    /// Create a reporting-configuration request record.
    ///
    /// # Panics
    /// Panics if `direction` is reserved. Use [`Self::try_new`] for untrusted input.
    #[must_use]
    pub const fn new(direction: u8, attribute_id: u16) -> Self {
        Self::try_new(direction, attribute_id).expect("reserved reporting direction")
    }

    /// Creates a record for a defined reporting direction.
    #[must_use]
    pub const fn try_new(direction: u8, attribute_id: u16) -> Option<Self> {
        match direction {
            SEND | RECEIVE => Some(Self {
                direction,
                attribute_id,
            }),
            _ => None,
        }
    }

    /// Return the reporting direction.
    #[must_use]
    pub const fn direction(&self) -> u8 {
        self.direction
    }

    /// Return the attribute identifier.
    #[must_use]
    pub const fn attribute_id(&self) -> u16 {
        self.attribute_id
    }
}

impl FromLeStream for Record {
    fn from_le_stream<I>(mut bytes: I) -> Option<Self>
    where
        I: Iterator<Item = u8>,
    {
        let direction = u8::from_le_stream(&mut bytes)?;
        let attribute_id = u16::from_le_stream(bytes)?;
        Self::try_new(direction, attribute_id)
    }
}

#[cfg(feature = "serde")]
impl TryFrom<RecordFields> for Record {
    type Error = &'static str;

    fn try_from(fields: RecordFields) -> Result<Self, Self::Error> {
        Self::try_new(fields.direction, fields.attribute_id).ok_or("reserved reporting direction")
    }
}
