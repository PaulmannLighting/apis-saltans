//! Common types used across the protocol.

use core::convert::Infallible;

use le_stream::{FromLeStream, ToLeStream};
use repr_discriminant::ReprDiscriminant;

pub use self::analog::{
    Int8, Int16, Int24, Int32, Int40, Int48, Int56, Int64, Uint8, Uint16, Uint24, Uint32, Uint40,
    Uint48, Uint56, Uint64,
};
pub use self::channel_list::{ChannelList, Pages};
pub use self::channels_field::ChannelsField;
pub use self::composite::{Array, Bag, LongOctStr, LongString, OctStr, Set, String, Structure};
pub use self::configuration_bitmask::ConfigurationBitmask;
pub use self::discrete::{
    Bool, Data8, Data16, Data24, Data32, Data40, Data48, Data56, Data64, Date, TimeOfDay,
    TryFromNaiveDateError, TryFromNaiveTimeError, TryIntoNaiveDateError, TryIntoNaiveTimeError,
    UtcTime,
};
pub use self::null::{NoData, Unknown};
use crate::{IeeeAddress, TypeId};

mod analog;
mod channel_list;
mod channels_field;
mod composite;
mod configuration_bitmask;
mod discrete;
mod null;
pub mod tlv;

macro_rules! zigbee_type_newtype {
    (
        $(#[$attr:meta])*
        $name:ident($inner:ty)
    ) => {
        $(#[$attr])*
        #[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
        #[derive(
            Clone,
            Copy,
            Debug,
            Default,
            Eq,
            Hash,
            Ord,
            PartialEq,
            PartialOrd,
            FromLeStream,
            ToLeStream,
        )]
        #[repr(transparent)]
        pub struct $name($inner);

        impl $name {
            /// Create a value from its raw representation.
            #[must_use]
            pub const fn new(value: $inner) -> Self {
                Self(value)
            }

            /// Return the raw representation.
            #[must_use]
            pub const fn into_inner(self) -> $inner {
                self.0
            }
        }

        impl From<$inner> for $name {
            fn from(value: $inner) -> Self {
                Self(value)
            }
        }

        impl From<$name> for $inner {
            fn from(value: $name) -> Self {
                value.0
            }
        }
    };
}

zigbee_type_newtype! {
    /// A 16-bit Zigbee bitmap.
    Map16(u16)
}

zigbee_type_newtype! {
    /// A 24-bit Zigbee bitmap, stored in wire order.
    Map24([u8; 3])
}

zigbee_type_newtype! {
    /// A 32-bit Zigbee bitmap.
    Map32(u32)
}

zigbee_type_newtype! {
    /// A 40-bit Zigbee bitmap, stored in wire order.
    Map40([u8; 5])
}

zigbee_type_newtype! {
    /// A 48-bit Zigbee bitmap, stored in wire order.
    Map48([u8; 6])
}

zigbee_type_newtype! {
    /// A 56-bit Zigbee bitmap, stored in wire order.
    Map56([u8; 7])
}

zigbee_type_newtype! {
    /// An 8-bit Zigbee enumeration.
    Enum8(Uint8)
}

zigbee_type_newtype! {
    /// A 16-bit Zigbee enumeration.
    Enum16(Uint16)
}

zigbee_type_newtype! {
    /// IEEE 754 binary16 stored as its exact bit pattern.
    SemiPrecision(u16)
}

zigbee_type_newtype! {
    /// IEEE 754 binary32 stored as its exact bit pattern.
    SinglePrecision(u32)
}

zigbee_type_newtype! {
    /// IEEE 754 binary64 stored as its exact bit pattern.
    DoublePrecision(u64)
}

impl SemiPrecision {
    /// Returns whether the value is a NaN, the ZCL floating-point non-value.
    #[must_use]
    pub const fn is_non_value(self) -> bool {
        const EXPONENT: u16 = 0x7c00;
        const FRACTION: u16 = 0x03ff;
        self.0 & EXPONENT == EXPONENT && self.0 & FRACTION != 0
    }
}

impl SinglePrecision {
    /// Returns whether the value is a NaN, the ZCL floating-point non-value.
    #[must_use]
    pub const fn is_non_value(self) -> bool {
        f32::from_bits(self.0).is_nan()
    }
}

impl DoublePrecision {
    /// Returns whether the value is a NaN, the ZCL floating-point non-value.
    #[must_use]
    pub const fn is_non_value(self) -> bool {
        f64::from_bits(self.0).is_nan()
    }
}

zigbee_type_newtype! {
    /// A Zigbee cluster identifier data value.
    ClusterId(u16)
}

zigbee_type_newtype! {
    /// A Zigbee attribute identifier data value.
    AttributeId(u16)
}

zigbee_type_newtype! {
    /// A `BACnet` object identifier data value.
    BacnetObjectId(u32)
}

// Generate the reporting view from the same variants so positional Serde formats keep their tags.
macro_rules! define_value_type {
    (
        $(#[$attr:meta])*
        pub enum Type {
            $($(#[$doc:meta])* $variant:ident $(($value:ty $(, $threshold:literal)?))? = $id:literal,)+
        }
    ) => {
        $(#[$attr])*
        pub enum Type {
            $($(#[$doc])* $variant $(($value))? = $id,)+
        }

        #[cfg(feature = "serde")]
        impl Type {
            /// Deserializes an optional reporting threshold in the existing `Type` representation.
            ///
            /// Date and time thresholds preserve the octets of the change, including zero.
            ///
            /// # Errors
            /// Returns an error for malformed Serde data.
            pub fn deserialize_optional_reportable_change<'de, D>(
                deserializer: D,
            ) -> Result<Option<Self>, D::Error>
            where
                D: serde::Deserializer<'de>,
            {
                use serde::Deserialize;

                #[derive(Deserialize)]
                #[serde(rename = "Type")]
                enum Threshold {
                    $($variant $(( $(#[serde(deserialize_with = $threshold)])? $value ))?,)+
                }

                let threshold = Option::<Threshold>::deserialize(deserializer)?;
                Ok(threshold.map(|value| match value {
                    $(define_value_type!(@variant Threshold, $variant $(($value, inner))?) =>
                        define_value_type!(@variant Type, $variant $(($value, inner))?),)+
                }))
            }
        }
    };
    (@variant $enum:ident, $variant:ident ($value:ty, $binding:ident)) => { $enum::$variant($binding) };
    (@variant $enum:ident, $variant:ident) => { $enum::$variant };
}

define_value_type! {
/// Commonly used type identifiers.
#[cfg_attr(
    feature = "serde",
    expect(clippy::unsafe_derive_deserialize),
    derive(serde::Serialize, serde::Deserialize)
)]
#[derive(
    Clone, Debug, Eq, Hash, Ord, PartialEq, PartialOrd, ReprDiscriminant, FromLeStream, ToLeStream,
)]
#[repr(u8)]
pub enum Type {
    /// Unknown type.
    Unknown = 0xff,

    /// No data type.
    NoData = 0x00,

    /// 8-bit data.
    Data8([u8; 1]) = 0x08,

    /// 16-bit data.
    Data16([u8; 2]) = 0x09,

    /// 24-bit data.
    Data24([u8; 3]) = 0x0a,

    /// 32-bit data.
    Data32([u8; 4]) = 0x0b,

    /// 40-bit data.
    Data40([u8; 5]) = 0x0c,

    /// 48-bit data.
    Data48([u8; 6]) = 0x0d,

    /// 56-bit data.
    Data56([u8; 7]) = 0x0e,

    /// 64-bit data.
    Data64([u8; 8]) = 0x0f,

    /// Boolean type.
    Boolean(Bool) = 0x10,

    /// 8-bit map.
    Map8(u8) = 0x18,

    /// 16-bit map.
    Map16(Map16) = 0x19,

    /// 32-bit map.
    Map32(Map32) = 0x1b,

    /// 64-bit map.
    Map64(u64) = 0x1f,

    /// 8-bit unsigned integer.
    Uint8(Uint8) = 0x20,

    /// 16-bit unsigned integer.
    Uint16(Uint16) = 0x21,

    /// 24-bit unsigned integer.
    Uint24(Uint24) = 0x22,

    /// 32-bit unsigned integer.
    Uint32(Uint32) = 0x23,

    /// 40-bit unsigned integer.
    Uint40(Uint40) = 0x24,

    /// 48-bit unsigned integer.
    Uint48(Uint48) = 0x25,

    /// 56-bit unsigned integer.
    Uint56(Uint56) = 0x26,

    /// 64-bit unsigned integer.
    Uint64(Uint64) = 0x27,

    /// 8-bit signed integer.
    Int8(Int8) = 0x28,

    /// 16-bit signed integer.
    Int16(Int16) = 0x29,

    /// 24-bit signed integer.
    Int24(Int24) = 0x2a,

    /// 32-bit signed integer.
    Int32(Int32) = 0x2b,

    /// 40-bit signed integer.
    Int40(Int40) = 0x2c,

    /// 48-bit signed integer.
    Int48(Int48) = 0x2d,

    /// 56-bit signed integer.
    Int56(Int56) = 0x2e,

    /// 64-bit signed integer.
    Int64(Int64) = 0x2f,

    ///8-bit enumerated type.
    Enum8(Enum8) = 0x30,

    /// 16-bit enumerated type.
    Enum16(Enum16) = 0x31,

    /// Octet string.
    OctetString(OctStr) = 0x41,

    /// String type.
    String(String) = 0x42,

    /// Time of day.
    TimeOfDay(TimeOfDay, "TimeOfDay::deserialize_reportable_change") = 0xe0,

    /// Date type.
    Date(Date, "Date::deserialize_reportable_change") = 0xe1,

    /// UTC time.
    UtcTime(UtcTime) = 0xe2,

    /// Cluster ID.
    ClusterId(ClusterId) = 0xe8,

    /// Attribute ID.
    AttributeId(AttributeId) = 0xe9,

    /// `BACnet` Object ID.
    BacnetObjectId(BacnetObjectId) = 0xea,

    /// IEEE Address.
    IeeeAddress(IeeeAddress) = 0xf0,

    /// 128-bit Key.
    Key128([u8; 16]) = 0xf1,

    // Keep added variants after the original variants for positional Serde formats.
    /// 24-bit map.
    Map24(Map24) = 0x1a,

    /// 40-bit map.
    Map40(Map40) = 0x1c,

    /// 48-bit map.
    Map48(Map48) = 0x1d,

    /// 56-bit map.
    Map56(Map56) = 0x1e,

    /// Semi-precision floating point.
    SemiPrecision(SemiPrecision) = 0x38,

    /// Single-precision floating point.
    SinglePrecision(SinglePrecision) = 0x39,

    /// Double-precision floating point.
    DoublePrecision(DoublePrecision) = 0x3a,

    /// Octet string with a 16-bit length.
    LongOctetString(LongOctStr) = 0x43,

    /// Character string with a 16-bit length.
    LongString(LongString) = 0x44,

    /// Homogeneous ordered array.
    Array(Array) = 0x48,

    /// Heterogeneous ordered structure.
    Structure(Structure) = 0x4c,

    /// Homogeneous unordered set.
    Set(Set) = 0x50,

    /// Homogeneous unordered bag.
    Bag(Bag) = 0x51,
}
}

impl Type {
    /// Returns whether this value can be carried as ZCL attribute data.
    ///
    /// Calendar thresholds can carry change bytes outside the range of calendar values.
    #[must_use]
    pub const fn is_valid_attribute_value(&self) -> bool {
        match self {
            Self::Unknown => false,
            Self::Date(date) => date.validate_value().is_ok(),
            Self::TimeOfDay(time) => time.is_valid_value(),
            _ => true,
        }
    }

    /// Reads the threshold for a reporting record with a separate datatype field.
    ///
    /// Date and time thresholds encode a change and may contain octets outside calendar ranges.
    pub fn read_reportable_change<I>(datatype: u8, bytes: I) -> Option<Self>
    where
        I: Iterator<Item = u8>,
    {
        match datatype {
            Date::ID => Date::read_reportable_change(bytes).map(Self::Date),
            TimeOfDay::ID => TimeOfDay::read_reportable_change(bytes).map(Self::TimeOfDay),
            _ => Self::from_le_stream(core::iter::once(datatype).chain(bytes)),
        }
    }
}

/// Conversion implementation for types that require `From<Type, Error: Into<Type>>`.
impl From<Infallible> for Type {
    fn from(value: Infallible) -> Self {
        match value {}
    }
}

macro_rules! impl_zigbee_type {
    ($id:literal => $variant:ident($type:ty)) => {
        impl_zigbee_type!($id => $type);

        impl From<$type> for Type {
            fn from(value: $type) -> Self {
                Self::$variant(value)
            }
        }

        impl TryFrom<Type> for $type {
            type Error = Type;

            fn try_from(value: Type) -> Result<Self, Self::Error> {
                if let Type::$variant(value) = value {
                    Ok(value)
                } else {
                    Err(value)
                }
            }
        }
    };
    ($id:literal => $($type:ty),+ $(,)?) => {
        $(
            impl TypeId for $type {
                const ID: u8 = $id;
            }
        )+
    };
}

impl_zigbee_type!(0x08 => [u8; 1]);
impl_zigbee_type!(0x09 => [u8; 2]);
impl_zigbee_type!(0x0a => [u8; 3]);
impl_zigbee_type!(0x0b => [u8; 4]);
impl_zigbee_type!(0x0c => [u8; 5]);
impl_zigbee_type!(0x0d => [u8; 6]);
impl_zigbee_type!(0x0e => [u8; 7]);
impl_zigbee_type!(0x0f => [u8; 8]);
impl_zigbee_type!(0x10 => Bool);
impl_zigbee_type!(0x18 => Map8(u8));
impl_zigbee_type!(0x19 => Map16(Map16));
impl_zigbee_type!(0x1a => Map24(Map24));
impl_zigbee_type!(0x1b => Map32(Map32));
impl_zigbee_type!(0x1c => Map40(Map40));
impl_zigbee_type!(0x1d => Map48(Map48));
impl_zigbee_type!(0x1e => Map56(Map56));
impl_zigbee_type!(0x1f => Map64(u64));
impl_zigbee_type!(0x20 => Uint8);
impl_zigbee_type!(0x21 => Uint16);
impl_zigbee_type!(0x22 => Uint24);
impl_zigbee_type!(0x23 => Uint32);
impl_zigbee_type!(0x24 => Uint40);
impl_zigbee_type!(0x25 => Uint48);
impl_zigbee_type!(0x26 => Uint56);
impl_zigbee_type!(0x27 => Uint64);
impl_zigbee_type!(0x28 => Int8);
impl_zigbee_type!(0x29 => Int16);
impl_zigbee_type!(0x2a => Int24);
impl_zigbee_type!(0x2b => Int32);
impl_zigbee_type!(0x2c => Int40);
impl_zigbee_type!(0x2d => Int48);
impl_zigbee_type!(0x2e => Int56);
impl_zigbee_type!(0x2f => Int64);
impl_zigbee_type!(0x30 => Enum8);
impl_zigbee_type!(0x31 => Enum16);
impl_zigbee_type!(0x38 => SemiPrecision(SemiPrecision));
impl_zigbee_type!(0x39 => SinglePrecision(SinglePrecision));
impl_zigbee_type!(0x3a => DoublePrecision(DoublePrecision));
impl<const CAPACITY: usize> TypeId for OctStr<CAPACITY> {
    const ID: u8 = 0x41;
}

impl<const CAPACITY: usize> TypeId for String<CAPACITY> {
    const ID: u8 = 0x42;
}

impl_zigbee_type!(0x43 => LongOctStr);
impl_zigbee_type!(0x44 => LongString);
impl_zigbee_type!(0x48 => Array);
impl_zigbee_type!(0x4c => Structure);
impl_zigbee_type!(0x50 => Set);
impl_zigbee_type!(0x51 => Bag);
impl_zigbee_type!(0xe0 => TimeOfDay);
impl_zigbee_type!(0xe1 => Date);
impl_zigbee_type!(0xe2 => UtcTime);
impl_zigbee_type!(0xe8 => ClusterId);
impl_zigbee_type!(0xe9 => AttributeId);
impl_zigbee_type!(0xea => BacnetObjectId);
impl_zigbee_type!(0xf0 => IeeeAddress);
impl_zigbee_type!(0xf1 => [u8; 16]);

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn associated_types_have_variant_ids() {
        assert_eq!(<[u8; 1]>::ID, 0x08);
        assert_eq!(Bool::ID, 0x10);
        assert_eq!(u8::ID, 0x18);
        assert_eq!(Map16::ID, 0x19);
        assert_eq!(Map32::ID, 0x1b);
        assert_eq!(Uint8::ID, 0x20);
        assert_eq!(Enum8::ID, 0x30);
        assert_eq!(Uint16::ID, 0x21);
        assert_eq!(Enum16::ID, 0x31);
        assert_eq!(ClusterId::ID, 0xe8);
        assert_eq!(AttributeId::ID, 0xe9);
        assert_eq!(BacnetObjectId::ID, 0xea);
        assert_eq!(IeeeAddress::ID, 0xf0);
        assert_eq!(<[u8; 16]>::ID, 0xf1);
    }

    #[test]
    fn bitmap_tags_and_widths_follow_the_wire_table() {
        extern crate alloc;

        for (tag, width) in (0x18..=0x1f).zip(1..=8) {
            let wire: alloc::vec::Vec<u8> = core::iter::once(tag).chain(1..=width).collect();
            let mut stream = wire.iter().copied().chain(core::iter::once(0xaa));
            let map = Type::from_le_stream(&mut stream).unwrap();
            assert_eq!(map.to_le_stream().collect::<alloc::vec::Vec<_>>(), wire);
            assert_eq!(stream.next(), Some(0xaa));
        }
        assert_eq!(u64::ID, 0x1f);
    }

    #[test]
    fn floating_point_values_preserve_nan_bits_and_wire_width() {
        const WIRES: &[&[u8]] = &[
            &[0x38, 0x01, 0x7c],
            &[0x39, 0x01, 0x00, 0x80, 0x7f],
            &[0x3a, 0x01, 0x00, 0x00, 0x00, 0x00, 0x00, 0xf0, 0x7f],
        ];
        for wire in WIRES {
            let mut bytes = wire.iter().copied().chain([0xaa]);
            let value = Type::from_le_stream(&mut bytes).unwrap();
            assert!(match value {
                Type::SemiPrecision(float) => float.is_non_value(),
                Type::SinglePrecision(float) => float.is_non_value(),
                Type::DoublePrecision(float) => float.is_non_value(),
                _ => false,
            });
            assert_eq!(bytes.next(), Some(0xaa));
            assert!(value.to_le_stream().eq(wire.iter().copied()));
        }
        assert!(!SemiPrecision::new(0x7c00).is_non_value());
    }

    #[test]
    fn long_strings_use_little_endian_lengths_and_distinct_non_values() {
        #[cfg(feature = "alloc")]
        let length = 256_u16;
        #[cfg(not(feature = "alloc"))]
        let length = u16::try_from(crate::constants::ZCL_VALUE_CAPACITY.min(256)).unwrap();
        let wire = core::iter::once(0x43)
            .chain(length.to_le_bytes())
            .chain(core::iter::repeat_n(0x45, usize::from(length)));
        let mut bytes = wire.clone().chain([0xaa]);
        let value = Type::from_le_stream(&mut bytes).unwrap();
        let Type::LongOctetString(octets) = &value else {
            panic!("expected long octet string");
        };
        assert_eq!(octets.as_bytes().unwrap().len(), usize::from(length));
        assert_eq!(bytes.next(), Some(0xaa));
        assert!(value.to_le_stream().eq(wire));

        for (wire, expected) in [([0x44, 0, 0], Some("")), ([0x44, 0xff, 0xff], None)] {
            let value = Type::from_le_stream(wire.into_iter()).unwrap();
            let Type::LongString(string) = &value else {
                panic!("expected long character string");
            };
            assert_eq!(string.try_as_str().unwrap(), expected);
            assert!(value.to_le_stream().eq(wire));
        }
        assert!(Type::from_le_stream([0x43, 2, 0, 1].into_iter()).is_none());
    }

    #[test]
    fn bitmap_and_float_wrappers_convert_through_type() {
        let bitmap = Map40::new([1, 2, 3, 4, 5]);
        let value = Type::from(bitmap);
        assert_eq!(Map40::try_from(value.clone()), Ok(bitmap));
        assert_eq!(SinglePrecision::try_from(value.clone()), Err(value));
        let float = SinglePrecision::new(0x3f80_0000);
        assert_eq!(SinglePrecision::try_from(Type::from(float)), Ok(float));
    }

    #[test]
    fn shared_representations_have_distinct_ids() {
        assert_ne!(Uint8::ID, Enum8::ID);
        assert_ne!(Uint16::ID, Enum16::ID);
        assert_ne!(Map16::ID, ClusterId::ID);
        assert_ne!(ClusterId::ID, AttributeId::ID);
        assert_ne!(Map32::ID, BacnetObjectId::ID);
    }
}
