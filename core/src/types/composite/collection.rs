#[cfg(feature = "alloc")]
use alloc::{borrow::Cow, collections::BTreeSet, vec::Vec};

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
                self.0.as_ref()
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
                    let key = if is_collection(datatype) {
                        Cow::Owned(canonical_key(datatype, value)?)
                    } else {
                        Cow::Borrowed(value)
                    };
                    if !seen.insert(key) {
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
        if equivalent(datatype, previous.get(start..reader.position)?, value) {
            return Some(true);
        }
    }
    Some(false)
}

const fn is_collection(datatype: u8) -> bool {
    matches!(datatype, ARRAY | STRUCTURE | SET | BAG)
}

#[derive(Clone)]
struct Elements<'a> {
    datatype: Option<u8>,
    count: u16,
    payload: &'a [u8],
}

impl<'a> Elements<'a> {
    fn new(kind: u8, payload: &'a [u8]) -> Option<Self> {
        let (datatype, payload) = if kind == STRUCTURE {
            (None, payload)
        } else {
            let (&datatype, payload) = payload.split_first()?;
            (Some(datatype), payload)
        };
        let (count, payload) = payload.split_first_chunk()?;
        Some(Self {
            datatype,
            count: u16::from_le_bytes(*count),
            payload,
        })
    }
}

impl<'a> Iterator for Elements<'a> {
    type Item = (u8, &'a [u8]);

    fn next(&mut self) -> Option<Self::Item> {
        if matches!(self.count, 0 | NON_VALUE) {
            return None;
        }
        let (datatype, payload) = if let Some(datatype) = self.datatype {
            (datatype, self.payload)
        } else {
            let (&datatype, payload) = self.payload.split_first()?;
            (datatype, payload)
        };
        // Both values were already walked by the validator before comparison.
        let mut reader = ValueReader::new(payload.iter().copied(), None);
        reader.value(datatype, 0)?;
        let (value, remaining) = payload.split_at_checked(reader.position)?;
        self.payload = remaining;
        self.count -= 1;
        Some((datatype, value))
    }
}

#[cfg(not(feature = "alloc"))]
fn equivalent(datatype: u8, left: &[u8], right: &[u8]) -> bool {
    if left == right {
        return true;
    }
    if !is_collection(datatype) {
        return false;
    }
    let (Some(left), Some(mut right)) = (
        Elements::new(datatype, left),
        Elements::new(datatype, right),
    ) else {
        return false;
    };
    if left.datatype != right.datatype || left.count != right.count {
        return false;
    }
    match datatype {
        SET => left
            .into_iter()
            .all(|element| right.clone().any(|other| equal_elements(element, other))),
        BAG => left.clone().all(|element| {
            let matches = |other| equal_elements(element, other);
            left.clone().filter(|&other| matches(other)).count()
                == right.clone().filter(|&other| matches(other)).count()
        }),
        _ => left.into_iter().all(|element| {
            right
                .next()
                .is_some_and(|other| equal_elements(element, other))
        }),
    }
}

#[cfg(not(feature = "alloc"))]
fn equal_elements(left: (u8, &[u8]), right: (u8, &[u8])) -> bool {
    left.0 == right.0 && equivalent(left.0, left.1, right.1)
}

#[cfg(feature = "alloc")]
fn canonical_key(datatype: u8, payload: &[u8]) -> Option<Vec<u8>> {
    let mut key = Vec::with_capacity(payload.len());
    append_canonical(datatype, payload, &mut key)?;
    Some(key)
}

#[cfg(feature = "alloc")]
fn append_canonical(datatype: u8, payload: &[u8], key: &mut Vec<u8>) -> Option<()> {
    if !is_collection(datatype) {
        key.extend_from_slice(payload);
        return Some(());
    }

    let elements = Elements::new(datatype, payload)?;
    let header_len = payload.len() - elements.payload.len();
    key.extend_from_slice(&payload[..header_len]);
    if matches!(elements.count, 0 | NON_VALUE) || elements.datatype == Some(NO_DATA) {
        return Some(());
    }

    if matches!(datatype, SET | BAG) {
        // Sort references to canonical encodings and preserve the original wire ordering.
        let mut encoded = Vec::with_capacity(elements.payload.len());
        let mut ranges = Vec::with_capacity(usize::from(elements.count));
        for (datatype, payload) in elements {
            let start = encoded.len();
            append_canonical(datatype, payload, &mut encoded)?;
            ranges.push(start..encoded.len());
        }
        ranges.sort_unstable_by(|left, right| encoded[left.clone()].cmp(&encoded[right.clone()]));
        for range in ranges {
            key.extend_from_slice(&encoded[range]);
        }
    } else {
        let structure = datatype == STRUCTURE;
        for (datatype, payload) in elements {
            if structure {
                key.push(datatype);
            }
            append_canonical(datatype, payload, key)?;
        }
    }
    Some(())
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
    fn nested_set_uniqueness_uses_value_equality() {
        const DUPLICATES: &[&[u8]] = &[
            &[0x50, 2, 0, 0x20, 2, 0, 1, 2, 0x20, 2, 0, 2, 1],
            &[0x51, 2, 0, 0x20, 3, 0, 1, 1, 2, 0x20, 3, 0, 2, 1, 1],
            &[
                0x48, 2, 0, 0x50, 1, 0, 0x20, 2, 0, 1, 2, 0x50, 1, 0, 0x20, 2, 0, 2, 1,
            ],
            &[
                0x4c, 2, 0, 1, 0, 0x50, 0x20, 2, 0, 1, 2, 1, 0, 0x50, 0x20, 2, 0, 2, 1,
            ],
        ];
        const DISTINCT: &[&[u8]] = &[
            &[0x48, 2, 0, 0x20, 2, 0, 1, 2, 0x20, 2, 0, 2, 1],
            &[0x51, 2, 0, 0x20, 3, 0, 1, 1, 2, 0x20, 3, 0, 1, 2, 2],
            &[0x4c, 2, 0, 2, 0, 0x20, 1, 0x10, 1, 2, 0, 0x10, 1, 0x20, 1],
        ];
        for payload in DUPLICATES {
            let mut stream = payload.iter().copied().chain([0xaa]);
            assert!(Set::from_le_stream(&mut stream).is_none());
            assert_eq!(stream.next(), Some(0xaa));
            assert!(Set::try_from(*payload).is_err());
        }

        for payload in DISTINCT {
            let set = Set::try_from(*payload).unwrap();
            assert!(set.to_le_stream().eq(payload.iter().copied()));
        }
    }

    #[cfg(feature = "alloc")]
    #[test]
    fn allocating_set_indexes_many_distinct_composite_values() {
        const COUNT: u16 = 512;
        let payload = core::iter::once(super::ARRAY)
            .chain(COUNT.to_le_bytes())
            .chain(
                (0..COUNT)
                    .rev()
                    .flat_map(|value| [0x21, 1, 0].into_iter().chain(value.to_le_bytes())),
            );
        let set = Set::from_le_stream_exact(payload.clone()).unwrap();
        assert_eq!(set.element_count(), Some(COUNT));
        assert!(set.to_le_stream().eq(payload));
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
