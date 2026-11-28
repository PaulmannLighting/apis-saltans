#[cfg(feature = "alloc")]
use alloc::collections::BTreeSet;

use le_stream::{FromLeStream, ToLeStream};

use super::storage::{ValueBytes, push};
use crate::types::Type;

const ARRAY: u8 = 0x48;
const STRUCTURE: u8 = 0x4c;
const SET: u8 = 0x50;
const BAG: u8 = 0x51;
const NO_DATA: u8 = 0x00;
const BOOLEAN: u8 = 0x10;
const SHORT_STRING_LENGTH: u8 = u8::MAX;
const NON_VALUE: u16 = u16::MAX;
const MAX_DEPTH: u8 = 15;

macro_rules! collection {
    ($(#[$doc:meta])* $name:ident, $tag:ident, $count_offset:expr) => {
        $(#[$doc])*
        #[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize),
            serde(try_from = "ValueBytes", into = "ValueBytes"))]
        #[derive(Clone, Debug, Eq, Hash, Ord, PartialEq, PartialOrd)]
        pub struct $name(ValueBytes);

        impl $name {
            /// Returns the collection payload, including the count and element types.
            #[must_use]
            pub fn as_bytes(&self) -> &[u8] {
                self.0.as_slice()
            }

            /// Returns the number of elements, or `None` for a collection non-value.
            #[must_use]
            pub fn element_count(&self) -> Option<u16> {
                let count = u16::from_le_bytes([self.0[$count_offset], self.0[$count_offset + 1]]);
                (count != NON_VALUE).then_some(count)
            }
        }

        impl TryFrom<&[u8]> for $name {
            type Error = le_stream::Error<Self>;

            fn try_from(payload: &[u8]) -> Result<Self, Self::Error> {
                Self::from_le_stream_exact(payload.iter().copied())
            }
        }

        impl FromLeStream for $name {
            fn from_le_stream<I>(bytes: I) -> Option<Self>
            where
                I: Iterator<Item = u8>,
            {
                read_collection($tag, bytes).map(Self)
            }
        }

        impl ToLeStream for $name {
            type Iter = <ValueBytes as IntoIterator>::IntoIter;

            fn to_le_stream(self) -> Self::Iter {
                self.0.into_iter()
            }
        }

        impl From<$name> for Type {
            fn from(value: $name) -> Self {
                Self::$name(value)
            }
        }

        impl TryFrom<Type> for $name {
            type Error = Type;

            fn try_from(value: Type) -> Result<Self, Self::Error> {
                if let Type::$name(value) = value {
                    Ok(value)
                } else {
                    Err(value)
                }
            }
        }

        #[cfg(feature = "serde")]
        impl TryFrom<ValueBytes> for $name {
            type Error = &'static str;

            fn try_from(payload: ValueBytes) -> Result<Self, Self::Error> {
                validate($tag, payload.as_slice()).ok_or("invalid ZCL collection")?;
                Ok(Self(payload))
            }
        }

        #[cfg(feature = "serde")]
        impl From<$name> for ValueBytes {
            fn from(value: $name) -> Self {
                value.0
            }
        }
    };
}

collection!(
    /// An ordered sequence whose elements all have the same ZCL datatype.
    Array,
    ARRAY,
    1
);
collection!(
    /// An ordered sequence of individually typed ZCL elements.
    Structure,
    STRUCTURE,
    0
);
collection!(
    /// An unordered collection of distinct elements of a single ZCL datatype.
    Set,
    SET,
    1
);
collection!(
    /// An unordered collection that permits repeated elements of one ZCL datatype.
    Bag,
    BAG,
    1
);

struct ValueReader<'a, I> {
    bytes: I,
    position: usize,
    encoded: Option<&'a [u8]>,
}

impl<'a, I> ValueReader<'a, I>
where
    I: Iterator<Item = u8>,
{
    const fn new(bytes: I, encoded: Option<&'a [u8]>) -> Self {
        Self {
            bytes,
            position: 0,
            encoded,
        }
    }

    fn byte(&mut self) -> Option<u8> {
        let byte = self.bytes.next()?;
        self.position += 1;
        Some(byte)
    }

    fn word(&mut self) -> Option<u16> {
        Some(u16::from_le_bytes([self.byte()?, self.byte()?]))
    }

    fn skip(&mut self, count: usize) -> Option<()> {
        if count != 0 {
            self.bytes.nth(count - 1)?;
            self.position += count;
        }
        Some(())
    }

    fn value(&mut self, datatype: u8, depth: u8) -> Option<()> {
        match datatype {
            BOOLEAN => crate::types::Bool::try_from(self.byte()?).ok().map(|_| ()),
            0x41 | 0x42 => {
                let count = self.byte()?;
                if count == SHORT_STRING_LENGTH {
                    Some(())
                } else {
                    self.skip(usize::from(count))
                }
            }
            0x43 | 0x44 => {
                let count = self.word()?;
                if count == NON_VALUE {
                    Some(())
                } else {
                    self.skip(usize::from(count))
                }
            }
            STRUCTURE => self.structure(depth),
            ARRAY | SET | BAG => self.homogeneous(datatype, depth),
            _ => self.skip(scalar_width(datatype)?),
        }
    }

    fn structure(&mut self, depth: u8) -> Option<()> {
        if depth == MAX_DEPTH {
            return None;
        }
        let count = self.word()?;
        if count != NON_VALUE {
            for _ in 0..count {
                let datatype = self.byte()?;
                self.value(datatype, depth + 1)?;
            }
        }
        Some(())
    }

    fn homogeneous(&mut self, kind: u8, depth: u8) -> Option<()> {
        if depth == MAX_DEPTH {
            return None;
        }
        let datatype = self.byte()?;
        let count = self.word()?;
        if count == NON_VALUE || count == 0 {
            return Some(());
        }
        if datatype == NO_DATA {
            return (kind != SET || count == 1).then_some(());
        }

        #[cfg(not(feature = "alloc"))]
        let elements_start = self.position;
        #[cfg(feature = "alloc")]
        let mut seen = BTreeSet::new();
        for _ in 0..count {
            let start = self.position;
            self.value(datatype, depth + 1)?;
            if let Some(encoded) = self.encoded.filter(|_| kind == SET) {
                let value = encoded.get(start..self.position)?;
                #[cfg(feature = "alloc")]
                {
                    if !seen.insert(value) {
                        return None;
                    }
                }
                #[cfg(not(feature = "alloc"))]
                {
                    let previous = encoded.get(elements_start..start)?;
                    if contains(previous, value, datatype, depth + 1)? {
                        return None;
                    }
                }
            }
        }
        Some(())
    }
}

#[cfg(not(feature = "alloc"))]
fn contains(previous: &[u8], value: &[u8], datatype: u8, depth: u8) -> Option<bool> {
    let mut reader = ValueReader::new(previous.iter().copied(), None);
    while reader.position < previous.len() {
        let start = reader.position;
        reader.value(datatype, depth)?;
        if previous.get(start..reader.position)? == value {
            return Some(true);
        }
    }
    Some(false)
}

fn validate(datatype: u8, payload: &[u8]) -> Option<()> {
    let mut reader = ValueReader::new(payload.iter().copied(), Some(payload));
    reader.value(datatype, 0)?;
    (reader.position == payload.len()).then_some(())
}

fn read_collection<I>(datatype: u8, bytes: I) -> Option<ValueBytes>
where
    I: Iterator<Item = u8>,
{
    let mut encoded = ValueBytes::new();
    let capture = bytes.map_while(|byte| push(&mut encoded, byte).map(|()| byte));
    ValueReader::new(capture, None).value(datatype, 0)?;
    validate(datatype, encoded.as_slice())?;
    Some(encoded)
}

const fn scalar_width(datatype: u8) -> Option<usize> {
    match datatype {
        NO_DATA => Some(0),
        0x08..=0x0f => Some((datatype - 0x08 + 1) as usize),
        0x18..=0x1f => Some((datatype - 0x18 + 1) as usize),
        0x20..=0x27 => Some((datatype - 0x20 + 1) as usize),
        0x28..=0x2f => Some((datatype - 0x28 + 1) as usize),
        0x30 => Some(1),
        0x31 | 0x38 | 0xe8 | 0xe9 => Some(2),
        0x39 | 0xe0..=0xe2 | 0xea => Some(4),
        0x3a | 0xf0 => Some(8),
        0xf1 => Some(16),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use le_stream::{FromLeStream, ToLeStream};

    use super::{Array, Set, Type};

    #[test]
    fn collections_preserve_nested_values_and_record_boundaries() {
        const WIRES: &[&[u8]] = &[
            &[0x48, 0x21, 2, 0, 0x34, 0x12, 0x78, 0x56],
            &[0x4c, 2, 0, 0x48, 0x20, 2, 0, 1, 2, 0x44, 0xff, 0xff],
            &[0x50, 0x20, 2, 0, 1, 2],
            &[0x51, 0x20, 2, 0, 1, 1],
            &[0x48, 0x20, 0xff, 0xff],
        ];
        for wire in WIRES {
            let mut bytes = wire.iter().copied().chain([0xaa]);
            let value = Type::from_le_stream(&mut bytes).unwrap();
            assert_eq!(bytes.next(), Some(0xaa));
            assert!(value.to_le_stream().eq(wire.iter().copied()));
        }
        assert_eq!(
            Array::try_from([0x20, 0xff, 0xff].as_slice())
                .unwrap()
                .element_count(),
            None
        );
    }

    #[test]
    fn collection_codec_rejects_truncation_duplicates_and_excessive_depth() {
        assert!(Type::from_le_stream([0x48, 0x21, 2, 0, 1, 0, 2].into_iter()).is_none());
        assert!(Set::try_from([0x42, 2, 0, 1, b'A', 1, b'A'].as_slice()).is_err());
        assert!(Array::try_from([0x10, 1, 0, 2].as_slice()).is_err());
        let nested = |depth| {
            core::iter::repeat_n([0x4c, 1, 0], depth)
                .flatten()
                .chain([0x20, 1])
        };
        assert!(Type::from_le_stream(nested(15)).is_some());
        assert!(Type::from_le_stream(nested(16)).is_none());
    }
}
