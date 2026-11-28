use core::iter::Chain;

use le_stream::{FromLeStream, ToLeStream};

use super::super::Selector;

/// Attribute record of a Read Attributes Structured command.
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[derive(Clone, Debug, Eq, Hash, Ord, PartialEq, PartialOrd, FromLeStream)]
pub struct Record {
    attribute_id: u16,
    selector: ReadSelector,
}

#[cfg_attr(
    feature = "serde",
    derive(serde::Serialize, serde::Deserialize),
    serde(try_from = "Selector")
)]
#[derive(Clone, Debug, Eq, Hash, Ord, PartialEq, PartialOrd)]
struct ReadSelector(Selector);

impl TryFrom<Selector> for ReadSelector {
    type Error = &'static str;

    fn try_from(selector: Selector) -> Result<Self, Self::Error> {
        if selector.operation() == 0 {
            Ok(Self(selector))
        } else {
            Err("a structured read selector only identifies an element")
        }
    }
}

impl FromLeStream for ReadSelector {
    fn from_le_stream<I>(bytes: I) -> Option<Self>
    where
        I: Iterator<Item = u8>,
    {
        Self::try_from(Selector::from_le_stream(bytes)?).ok()
    }
}

impl Record {
    /// Create a structured read attribute record when the selector has no write operation.
    #[must_use]
    pub fn new(attribute_id: u16, selector: Selector) -> Option<Self> {
        Some(Self {
            attribute_id,
            selector: selector.try_into().ok()?,
        })
    }

    /// Return the attribute identifier.
    #[must_use]
    pub const fn attribute_id(&self) -> u16 {
        self.attribute_id
    }

    /// Return the selector.
    #[must_use]
    pub const fn selector(&self) -> &Selector {
        &self.selector.0
    }
}

impl ToLeStream for Record {
    type Iter = Chain<<u16 as ToLeStream>::Iter, <Selector as ToLeStream>::Iter>;

    fn to_le_stream(self) -> Self::Iter {
        self.attribute_id
            .to_le_stream()
            .chain(self.selector.0.to_le_stream())
    }
}
