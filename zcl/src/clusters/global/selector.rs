//! Structured attribute selector.

#[cfg(feature = "alloc")]
use alloc::vec::Vec;

use le_stream::{FromLeStream, ToLeStream};

use crate::storage::{Indexes, WireBytes};

const LIMIT: usize = 0x0f;
const INDICATOR_OFFSET: usize = 4;
const WRITE: u8 = 0;
const REMOVE: u8 = 2;

/// Selector for structured attribute access.
///
/// The selector contains the nested element indices of an array, structure, set,
/// or bag. For structured write commands, `operation` carries the upper nibble
/// of the selector indicator: `0` writes the selected element, `1` adds an
/// element to a set or bag, and `2` removes an element from a set or bag.
#[cfg_attr(
    feature = "serde",
    derive(serde::Serialize, serde::Deserialize),
    serde(try_from = "SelectorFields")
)]
#[derive(Clone, Debug, Eq, Hash, Ord, PartialEq, PartialOrd)]
pub struct Selector {
    operation: u8,
    indexes: Indexes,
}

#[cfg(feature = "serde")]
#[derive(serde::Deserialize)]
struct SelectorFields {
    operation: u8,
    indexes: Indexes,
}

#[cfg(feature = "serde")]
impl TryFrom<SelectorFields> for Selector {
    type Error = &'static str;

    fn try_from(fields: SelectorFields) -> Result<Self, Self::Error> {
        Self::new(fields.operation, fields.indexes).ok_or("invalid ZCL selector")
    }
}

impl Selector {
    /// Create a selector for a whole attribute.
    #[must_use]
    pub fn whole() -> Self {
        Self {
            operation: WRITE,
            indexes: Indexes::default(),
        }
    }

    /// Create a structured attribute selector.
    ///
    /// Returns `None` for a reserved operation or more than 15 nested indices.
    #[must_use]
    pub fn new(operation: u8, indexes: Indexes) -> Option<Self> {
        (operation <= REMOVE && indexes.len() <= LIMIT).then_some(Self { operation, indexes })
    }

    /// Return the structured write operation.
    #[must_use]
    pub const fn operation(&self) -> u8 {
        self.operation
    }

    /// Return the nested element indices.
    #[must_use]
    pub fn indexes(&self) -> &[u16] {
        &self.indexes
    }
}

impl FromLeStream for Selector {
    fn from_le_stream<T>(mut bytes: T) -> Option<Self>
    where
        T: Iterator<Item = u8>,
    {
        let indicator = u8::from_le_stream(&mut bytes)?;
        let operation = indicator >> INDICATOR_OFFSET;
        if operation > REMOVE {
            return None;
        }
        let count = usize::from(indicator) & LIMIT;
        #[cfg(feature = "alloc")]
        let mut indexes = Vec::with_capacity(count);
        #[cfg(not(feature = "alloc"))]
        let mut indexes = Indexes::new();

        for _ in 0..count {
            let index = u16::from_le_stream(&mut bytes)?;
            #[cfg(feature = "alloc")]
            indexes.push(index);
            #[cfg(not(feature = "alloc"))]
            indexes.push(index).ok()?;
        }

        #[cfg(feature = "alloc")]
        let indexes = indexes.into_boxed_slice();
        Self::new(operation, indexes)
    }
}

impl ToLeStream for Selector {
    type Iter = <WireBytes as IntoIterator>::IntoIter;

    fn to_le_stream(self) -> Self::Iter {
        let count = u8::try_from(self.indexes.len())
            .expect("selector constructor limits index count to 15");
        let indicator = (self.operation << INDICATOR_OFFSET) | count;
        let mut bytes = WireBytes::new();

        bytes.push(indicator);
        bytes.extend(self.indexes.into_iter().flat_map(ToLeStream::to_le_stream));
        bytes.into_iter()
    }
}

#[cfg(test)]
mod tests {
    use le_stream::{FromLeStream, ToLeStream};

    use super::Selector;
    use crate::global::read_attributes_structured::Record;

    #[test]
    fn selectors_reject_reserved_operations_and_read_only_indicators() {
        let indexes = super::Indexes::default();
        assert!(Selector::new(3, indexes.clone()).is_none());
        assert!(Selector::new(16, indexes).is_none());
        assert!(Selector::from_le_stream([0x30].into_iter()).is_none());
        assert!(Record::from_le_stream([0x34, 0x12, 0x10].into_iter()).is_none());
        let read = Record::from_le_stream([0x34, 0x12, 0x01, 0x05, 0x00].into_iter()).unwrap();
        assert_eq!(read.selector().indexes(), [5]);
        assert!(read.to_le_stream().eq([0x34, 0x12, 0x01, 0x05, 0x00]));
        let write = Selector::from_le_stream([0x21, 0x05, 0x00].into_iter()).unwrap();
        assert_eq!(write.operation(), 2);
        assert!(Record::new(0x1234, write.clone()).is_none());
        assert!(write.to_le_stream().eq([0x21, 0x05, 0x00]));
    }
}
