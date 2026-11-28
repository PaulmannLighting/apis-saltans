use core::iter::Chain;

use le_stream::{FromLeStream, ToLeStream};
use zb_core::types::Type;

use super::super::attribute_value::AttributeValue;

/// Write Attributes record.
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[derive(Clone, Debug, Eq, Hash, Ord, PartialEq, PartialOrd, FromLeStream)]
pub struct Record {
    id: u16,
    typ: AttributeValue,
}

impl ToLeStream for Record {
    type Iter = Chain<<u16 as ToLeStream>::Iter, <Type as ToLeStream>::Iter>;

    fn to_le_stream(self) -> Self::Iter {
        self.id
            .to_le_stream()
            .chain(Type::from(self.typ).to_le_stream())
    }
}

impl Record {
    /// Create a new record.
    ///
    /// # Panics
    /// Panics if `typ` cannot be carried as attribute data. Use [`Self::try_new`] for untrusted input.
    #[must_use]
    pub const fn new(id: u16, typ: Type) -> Self {
        Self {
            id,
            typ: AttributeValue::new(typ),
        }
    }

    /// Creates a record if `typ` is valid attribute data.
    #[must_use]
    pub fn try_new(id: u16, typ: Type) -> Option<Self> {
        Some(Self {
            id,
            typ: typ.try_into().ok()?,
        })
    }

    /// Return the ID of the attribute to write.
    #[must_use]
    pub const fn id(&self) -> u16 {
        self.id
    }
}
