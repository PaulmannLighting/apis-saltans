use le_stream::{FromLeStream, ToLeStream};

use super::super::Selector;

const SUCCESS: u8 = crate::Status::Success as u8;

/// Write status record of a Write Attributes Structured response.
#[cfg_attr(
    feature = "serde",
    derive(serde::Serialize, serde::Deserialize),
    serde(try_from = "StatusFields")
)]
#[derive(Clone, Debug, Eq, Hash, Ord, PartialEq, PartialOrd, ToLeStream)]
pub struct Status {
    code: u8,
    attribute_id: Option<u16>,
    selector: Option<Selector>,
}

impl Status {
    /// Creates a status record when success has no fields and failure specifies a complete selector.
    #[must_use]
    pub fn new(status: u8, attribute_id: Option<u16>, selector: Option<Selector>) -> Option<Self> {
        match (status, attribute_id, selector) {
            (SUCCESS, None, None) => Some(Self::success()),
            (code, Some(attribute_id), Some(selector)) if code != SUCCESS => Some(Self {
                code,
                attribute_id: Some(attribute_id),
                selector: Some(selector),
            }),
            _ => None,
        }
    }

    /// Creates a request-wide success record.
    #[must_use]
    pub const fn success() -> Self {
        Self {
            code: SUCCESS,
            attribute_id: None,
            selector: None,
        }
    }

    /// Return the raw status code.
    #[must_use]
    pub const fn status(&self) -> u8 {
        self.code
    }

    /// Return the attribute identifier, if present.
    #[must_use]
    pub const fn attribute_id(&self) -> Option<u16> {
        self.attribute_id
    }

    /// Return the selector, if present.
    #[must_use]
    pub const fn selector(&self) -> Option<&Selector> {
        self.selector.as_ref()
    }
}

impl FromLeStream for Status {
    fn from_le_stream<I>(mut bytes: I) -> Option<Self>
    where
        I: Iterator<Item = u8>,
    {
        let code = bytes.next()?;
        if code == SUCCESS {
            Some(Self::success())
        } else {
            let attribute_id = u16::from_le_stream(&mut bytes)?;
            let selector = Selector::from_le_stream(bytes)?;
            Self::new(code, Some(attribute_id), Some(selector))
        }
    }
}

#[cfg(feature = "serde")]
#[derive(serde::Deserialize)]
struct StatusFields {
    code: u8,
    attribute_id: Option<u16>,
    selector: Option<Selector>,
}

#[cfg(feature = "serde")]
impl TryFrom<StatusFields> for Status {
    type Error = &'static str;

    fn try_from(fields: StatusFields) -> Result<Self, Self::Error> {
        Self::new(fields.code, fields.attribute_id, fields.selector)
            .ok_or("invalid Write Attributes Structured status record")
    }
}
