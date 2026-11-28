use le_stream::{FromLeStream, ToLeStream};

use super::ReportingDirection;
use crate::Status;

const SUCCESS: u8 = Status::Success as u8;

/// The outcome of a reporting configuration request, or the failure of a single record.
#[cfg_attr(
    feature = "serde",
    derive(serde::Serialize, serde::Deserialize),
    serde(try_from = "StatusFields")
)]
#[derive(Clone, Copy, Debug, Eq, Hash, Ord, PartialEq, PartialOrd, ToLeStream)]
pub struct AttributeStatus {
    status: u8,
    direction: Option<u8>,
    attribute_id: Option<u16>,
}

#[cfg(feature = "serde")]
#[derive(serde::Deserialize)]
struct StatusFields {
    status: u8,
    direction: Option<u8>,
    attribute_id: Option<u16>,
}

impl AttributeStatus {
    /// Creates a complete status record, or returns `None` if the fields disagree with the status.
    #[must_use]
    pub fn new(status: Status, direction: Option<u8>, attribute_id: Option<u16>) -> Option<Self> {
        Self::from_fields(status as u8, direction, attribute_id)
    }

    /// Creates a success record for all requested attributes.
    #[must_use]
    pub const fn success() -> Self {
        Self {
            status: SUCCESS,
            direction: None,
            attribute_id: None,
        }
    }

    /// Creates a failure record with its direction and attribute identifier.
    #[must_use]
    pub fn failure(
        status: Status,
        direction: ReportingDirection,
        attribute_id: u16,
    ) -> Option<Self> {
        Self::new(status, Some(direction as u8), Some(attribute_id))
    }

    /// Returns the raw status.
    #[must_use]
    pub const fn status(&self) -> u8 {
        self.status
    }

    /// Returns the direction for a failed configuration.
    #[must_use]
    pub const fn direction(&self) -> Option<u8> {
        self.direction
    }

    /// Returns the attribute identifier for a failed configuration.
    #[must_use]
    pub const fn attribute_id(&self) -> Option<u16> {
        self.attribute_id
    }

    fn from_fields(status: u8, direction: Option<u8>, attribute_id: Option<u16>) -> Option<Self> {
        match (status, direction, attribute_id) {
            (SUCCESS, None, None) => Some(Self::success()),
            (status, Some(direction), Some(attribute_id))
                if status != SUCCESS && ReportingDirection::try_from(direction).is_ok() =>
            {
                Some(Self {
                    status,
                    direction: Some(direction),
                    attribute_id: Some(attribute_id),
                })
            }
            _ => None,
        }
    }
}

impl FromLeStream for AttributeStatus {
    fn from_le_stream<I>(mut bytes: I) -> Option<Self>
    where
        I: Iterator<Item = u8>,
    {
        let status = bytes.next()?;
        if status == SUCCESS {
            Some(Self::success())
        } else {
            let direction = bytes.next()?;
            let attribute_id = u16::from_le_stream(bytes)?;
            Self::from_fields(status, Some(direction), Some(attribute_id))
        }
    }
}

#[cfg(feature = "serde")]
impl TryFrom<StatusFields> for AttributeStatus {
    type Error = &'static str;

    fn try_from(fields: StatusFields) -> Result<Self, Self::Error> {
        Self::from_fields(fields.status, fields.direction, fields.attribute_id)
            .ok_or("invalid Configure Reporting status record")
    }
}
