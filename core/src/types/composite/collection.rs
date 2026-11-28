#[cfg(feature = "alloc")]
use alloc::{borrow::Cow, collections::BTreeSet, vec::Vec};
use core::cmp::Ordering;
use core::hash::{Hash, Hasher};

use le_stream::{FromLeStream, ToLeStream};

use super::storage::{ValueBytes, push};
use crate::TypeId;
use crate::types::{Date, TimeOfDay, Type};

const ARRAY: u8 = 0x48;
const STRUCTURE: u8 = 0x4c;
const SET: u8 = 0x50;
const BAG: u8 = 0x51;
const NO_DATA: u8 = 0x00;
const BOOLEAN: u8 = 0x10;
const OCTET_STRING: u8 = 0x41;
const CHARACTER_STRING: u8 = 0x42;
const LONG_OCTET_STRING: u8 = 0x43;
const LONG_CHARACTER_STRING: u8 = 0x44;
const SHORT_STRING_LENGTH: u8 = u8::MAX;
const NON_VALUE: u16 = u16::MAX;
const MAX_DEPTH: u8 = 15;
const FLOAT_SIGN_BIT: u8 = 0x80;
const ZERO_FLOAT_BYTES: [u8; size_of::<f64>()] = [0; size_of::<f64>()];

macro_rules! collection {
    ($(#[$doc:meta])* $name:ident, $tag:ident, $count_offset:expr) => {
        $(#[$doc])*
        #[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize),
            serde(try_from = "ValueBytes", into = "ValueBytes"))]
        #[derive(Clone, Debug)]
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
    #[derive(Eq, Hash, Ord, PartialEq, PartialOrd)]
    Array,
    ARRAY,
    1
);
collection!(
    /// An ordered sequence of individually typed ZCL elements.
    #[derive(Eq, Hash, Ord, PartialEq, PartialOrd)]
    Structure,
    STRUCTURE,
    0
);
collection!(
    /// An unordered collection of distinct elements of a single ZCL datatype.
    ///
    /// Equality, ordering, and hashing use element values. Wire encoding preserves the input order.
    Set,
    SET,
    1
);
collection!(
    /// An unordered collection that permits repeated elements of one ZCL datatype.
    #[derive(Eq, Hash, Ord, PartialEq, PartialOrd)]
    Bag,
    BAG,
    1
);

impl Set {
    fn semantic_key(&self) -> ValueBytes {
        canonical_key(SET, self.as_bytes()).expect("validated Set has a canonical encoding")
    }
}

impl PartialEq for Set {
    fn eq(&self, other: &Self) -> bool {
        self.as_bytes() == other.as_bytes() || self.semantic_key() == other.semantic_key()
    }
}

impl Eq for Set {}

impl PartialOrd for Set {
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}

impl Ord for Set {
    fn cmp(&self, other: &Self) -> Ordering {
        self.semantic_key().cmp(&other.semantic_key())
    }
}

impl Hash for Set {
    fn hash<H>(&self, state: &mut H)
    where
        H: Hasher,
    {
        self.semantic_key().hash(state);
    }
}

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
            Date::ID => Date::from_le_stream(core::iter::from_fn(|| self.byte())).map(|_| ()),
            TimeOfDay::ID => {
                TimeOfDay::from_le_stream(core::iter::from_fn(|| self.byte())).map(|_| ())
            }
            OCTET_STRING | CHARACTER_STRING => {
                let count = self.byte()?;
                if count == SHORT_STRING_LENGTH {
                    Some(())
                } else {
                    self.skip(usize::from(count))
                }
            }
            LONG_OCTET_STRING | LONG_CHARACTER_STRING => {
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
        #[cfg(not(feature = "alloc"))]
        let header_start = self.position;
        let datatype = self.byte()?;
        let count = self.word()?;
        if count == NON_VALUE || count == 0 {
            return (matches!(datatype, BOOLEAN | OCTET_STRING..=LONG_CHARACTER_STRING)
                || is_collection(datatype)
                || scalar_width(datatype).is_some())
            .then_some(());
        }
        if datatype == NO_DATA {
            return (kind != SET || count == 1).then_some(());
        }

        #[cfg(feature = "alloc")]
        let mut seen = BTreeSet::new();
        for _ in 0..count {
            #[cfg(feature = "alloc")]
            let start = self.position;
            self.value(datatype, depth + 1)?;
            #[cfg(feature = "alloc")]
            if let Some(encoded) = self.encoded.filter(|_| kind == SET) {
                let value = encoded.get(start..self.position)?;
                let key = if is_collection(datatype) || is_negative_zero(datatype, value) {
                    Cow::Owned(canonical_key(datatype, value)?)
                } else {
                    Cow::Borrowed(value)
                };
                if !seen.insert(key) {
                    return None;
                }
            }
        }
        #[cfg(not(feature = "alloc"))]
        if let Some(encoded) = self.encoded.filter(|_| kind == SET) {
            let key = canonical_key(SET, encoded.get(header_start..self.position)?)?;
            let mut elements = Elements::new(SET, key.as_slice())?;
            let (_, first) = elements.next()?;
            let mut previous = first;
            for (_, next) in elements {
                if previous == next {
                    return None;
                }
                previous = next;
            }
        }
        Some(())
    }
}

const fn is_collection(datatype: u8) -> bool {
    matches!(datatype, ARRAY | STRUCTURE | SET | BAG)
}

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

fn is_negative_zero(datatype: u8, payload: &[u8]) -> bool {
    matches!(datatype, 0x38..=0x3a)
        && payload.split_last().is_some_and(|(&sign, rest)| {
            sign == FLOAT_SIGN_BIT && rest.iter().all(|&byte| byte == 0)
        })
}

fn canonical_key(datatype: u8, payload: &[u8]) -> Option<ValueBytes> {
    #[cfg(feature = "alloc")]
    let mut key = ValueBytes::with_capacity(payload.len());
    #[cfg(not(feature = "alloc"))]
    let mut key = ValueBytes::new();
    append_canonical(datatype, payload, &mut key)?;
    Some(key)
}

#[cfg_attr(
    feature = "alloc",
    expect(
        clippy::unnecessary_wraps,
        reason = "bounded key storage can run out of space"
    )
)]
fn extend_key(key: &mut ValueBytes, bytes: &[u8]) -> Option<()> {
    #[cfg(feature = "alloc")]
    {
        key.extend_from_slice(bytes);
        Some(())
    }
    #[cfg(not(feature = "alloc"))]
    {
        key.extend_from_slice(bytes).ok()
    }
}

fn append_canonical(datatype: u8, payload: &[u8], key: &mut ValueBytes) -> Option<()> {
    if !is_collection(datatype) {
        let bytes = if is_negative_zero(datatype, payload) {
            ZERO_FLOAT_BYTES.get(..payload.len())?
        } else {
            payload
        };
        return extend_key(key, bytes);
    }

    let elements = Elements::new(datatype, payload)?;
    let header_len = payload.len() - elements.payload.len();
    extend_key(key, &payload[..header_len])?;
    if matches!(elements.count, 0 | NON_VALUE) || elements.datatype == Some(NO_DATA) {
        return Some(());
    }

    if matches!(datatype, SET | BAG) {
        return append_unordered(elements, key);
    }

    let structure = datatype == STRUCTURE;
    for (datatype, payload) in elements {
        if structure {
            push(key, datatype)?;
        }
        append_canonical(datatype, payload, key)?;
    }
    Some(())
}

#[cfg(feature = "alloc")]
fn append_unordered(elements: Elements<'_>, key: &mut ValueBytes) -> Option<()> {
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
    Some(())
}

#[cfg(not(feature = "alloc"))]
fn append_unordered(elements: Elements<'_>, key: &mut ValueBytes) -> Option<()> {
    let start = key.len();
    for (datatype, payload) in elements {
        let new_value_start = key.len();
        append_canonical(datatype, payload, key)?;
        let new_value = &key[new_value_start..];
        let width = new_value.len();

        // The key already contains a sorted prefix. Insert the new value there
        // without allocating another buffer or changing the original wire bytes.
        let sorted = &key[start..new_value_start];
        let mut reader = ValueReader::new(sorted.iter().copied(), None);
        let mut index = 0;
        while index < sorted.len() {
            reader.value(datatype, 0)?;
            if &sorted[index..reader.position] > new_value {
                break;
            }
            index = reader.position;
        }
        key[start + index..].rotate_right(width);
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

    use super::{ARRAY, Array, BAG, NO_DATA, NON_VALUE, SET, STRUCTURE, Set, Type};
    use crate::TypeId;
    use crate::types::{Date, TimeOfDay};

    const UNKNOWN: u8 = 0xff;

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
    fn empty_and_non_value_collections_require_a_defined_element_type() {
        const RESERVED_TYPE: u8 = 0x55;
        const DEFINED_TYPES: [u8; 4] = [NO_DATA, 0x10, 0x42, SET];
        for collection_type in [ARRAY, SET, BAG] {
            for count in [0, NON_VALUE] {
                let bytes = count.to_le_bytes();
                for datatype in DEFINED_TYPES {
                    let wire = [collection_type, datatype, bytes[0], bytes[1]];
                    let value = Type::from_le_stream_exact(wire.into_iter()).unwrap();
                    assert!(value.to_le_stream().eq(wire));
                }
                for datatype in [UNKNOWN, RESERVED_TYPE] {
                    let invalid = [collection_type, datatype, bytes[0], bytes[1]];
                    assert!(Type::from_le_stream(invalid.into_iter()).is_none());
                }
            }
        }
    }

    #[test]
    fn collection_counts_with_zero_width_elements_keep_their_wire_boundaries() {
        const NO_DATA_ARRAY: [u8; 4] = [ARRAY, NO_DATA, 2, 0];
        let mut bytes = NO_DATA_ARRAY.into_iter().chain([0xaa]);
        let value = Type::from_le_stream(&mut bytes).unwrap();
        assert_eq!(bytes.next(), Some(0xaa));
        assert!(value.to_le_stream().eq(NO_DATA_ARRAY));
        assert!(Set::try_from([NO_DATA, 2, 0].as_slice()).is_err());
    }

    #[test]
    fn unknown_is_a_type_marker_and_cannot_describe_collection_elements() {
        for wire in [
            [ARRAY, UNKNOWN, 1, 0],
            [SET, UNKNOWN, 1, 0],
            [BAG, UNKNOWN, 1, 0],
            [STRUCTURE, 1, 0, UNKNOWN],
        ] {
            assert!(Type::from_le_stream_exact(wire.into_iter()).is_err());
        }
        assert_eq!(
            Type::from_le_stream_exact([UNKNOWN].into_iter()),
            Ok(Type::Unknown)
        );
    }

    #[test]
    fn collections_validate_calendar_elements() {
        const PARTIAL_DATE: [u8; 8] = [STRUCTURE, 1, 0, Date::ID, 0xff, 2, 29, 0xff];
        let mut stream = PARTIAL_DATE.into_iter().chain([0xaa]);
        let date = Type::from_le_stream(&mut stream).unwrap();
        assert!(date.to_le_stream().eq(PARTIAL_DATE));
        assert_eq!(stream.next(), Some(0xaa));
        for invalid in [
            [STRUCTURE, 1, 0, Date::ID, 0xff, 13, 29, 0xff],
            [STRUCTURE, 1, 0, Date::ID, 124, 2, 29, 5],
            [ARRAY, TimeOfDay::ID, 1, 0, 24, 0, 0, 0],
        ] {
            assert!(Type::from_le_stream_exact(invalid.into_iter()).is_err());
        }
    }

    #[cfg(feature = "serde")]
    #[test]
    fn serde_rejects_unknown_collection_elements() {
        use serde::Deserialize;
        use serde::de::value::{Error, SeqDeserializer};

        use super::Structure;

        assert!(
            Array::deserialize(SeqDeserializer::<_, Error>::new(
                [UNKNOWN, 1, 0].into_iter()
            ))
            .is_err()
        );
        assert!(
            Structure::deserialize(SeqDeserializer::<_, Error>::new(
                [1, 0, UNKNOWN].into_iter()
            ))
            .is_err()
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

    #[test]
    fn floating_point_sets_reject_duplicate_signed_zeroes() {
        for (datatype, width) in [(0x38, 2), (0x39, 4), (0x3a, 8)] {
            let duplicate = [datatype, 2, 0]
                .into_iter()
                .chain(core::iter::repeat_n(0, 2 * width - 1))
                .chain([super::FLOAT_SIGN_BIT]);
            assert!(Set::from_le_stream_exact(duplicate).is_err());

            let positive = [datatype, 1, 0]
                .into_iter()
                .chain(core::iter::repeat_n(0, width));
            let negative = [datatype, 1, 0]
                .into_iter()
                .chain(core::iter::repeat_n(0, width - 1))
                .chain([super::FLOAT_SIGN_BIT]);
            let positive = Set::from_le_stream_exact(positive).unwrap();
            let negative_value = Set::from_le_stream_exact(negative.clone()).unwrap();
            assert_eq!(positive, negative_value);
            assert!(negative_value.to_le_stream().eq(negative));
        }
    }

    #[test]
    fn set_equality_ordering_and_hash_ignore_wire_order() {
        extern crate std;

        use core::hash::{BuildHasher, BuildHasherDefault};
        use std::hash::DefaultHasher;

        let a = Set::try_from([0x20, 2, 0, 12, 34].as_slice()).unwrap();
        let b = Set::try_from([0x20, 2, 0, 34, 12].as_slice()).unwrap();
        assert_eq!(a, b);
        assert!(a.cmp(&b).is_eq());
        let hasher = BuildHasherDefault::<DefaultHasher>::default();
        assert_eq!(hasher.hash_one(&a), hasher.hash_one(&b));
        assert_ne!(a.as_bytes(), b.as_bytes());
    }

    #[cfg(feature = "alloc")]
    #[test]
    fn allocating_set_indexes_many_distinct_composite_values() {
        const COUNT: u16 = 512;
        let payload = core::iter::once(ARRAY).chain(COUNT.to_le_bytes()).chain(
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
