use core::iter::Chain;

use le_stream::{FromLeStream, ToLeStream};
use zb_core::types::Type;

use super::super::Selector;
use super::super::attribute_value::AttributeValue;

/// Write attribute record of a Write Attributes Structured command.
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[derive(Clone, Debug, Eq, Hash, Ord, PartialEq, PartialOrd, FromLeStream)]
pub struct Record {
    attribute_id: u16,
    selector: Selector,
    data: AttributeValue,
}

impl ToLeStream for Record {
    type Iter = Chain<
        Chain<<u16 as ToLeStream>::Iter, <Selector as ToLeStream>::Iter>,
        <Type as ToLeStream>::Iter,
    >;

    fn to_le_stream(self) -> Self::Iter {
        self.attribute_id
            .to_le_stream()
            .chain(self.selector.to_le_stream())
            .chain(Type::from(self.data).to_le_stream())
    }
}

impl Record {
    /// Create a structured write attribute record.
    ///
    /// # Panics
    /// Panics if `data` cannot be carried as attribute data. Use [`Self::try_new`] for untrusted input.
    #[must_use]
    pub const fn new(attribute_id: u16, selector: Selector, data: Type) -> Self {
        Self {
            attribute_id,
            selector,
            data: AttributeValue::new(data),
        }
    }

    /// Creates a structured write record if `data` is valid attribute data.
    #[must_use]
    pub fn try_new(attribute_id: u16, selector: Selector, data: Type) -> Option<Self> {
        Some(Self {
            attribute_id,
            selector,
            data: data.try_into().ok()?,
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
        &self.selector
    }

    /// Return the typed attribute data.
    #[must_use]
    pub const fn data(&self) -> &Type {
        self.data.as_type()
    }
}
