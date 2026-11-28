use core::iter::Chain;
use core::str::{Utf8Error, from_utf8};

use le_stream::{FromLeStream, ToLeStream};

use super::storage::{ValueBytes, push};
use crate::types::Type;

const NON_VALUE_LENGTH: u16 = u16::MAX;

/// An octet string with a 16-bit ZCL length field.
#[cfg_attr(
    feature = "serde",
    derive(serde::Serialize, serde::Deserialize),
    serde(try_from = "Option<ValueBytes>", into = "Option<ValueBytes>")
)]
#[derive(Clone, Debug, Eq, Hash, Ord, PartialEq, PartialOrd)]
pub struct LongOctStr(Option<ValueBytes>);

/// A character string with a 16-bit ZCL length field.
#[cfg_attr(
    feature = "serde",
    derive(serde::Serialize, serde::Deserialize),
    serde(transparent)
)]
#[derive(Clone, Debug, Default, Eq, Hash, Ord, PartialEq, PartialOrd, FromLeStream, ToLeStream)]
pub struct LongString(LongOctStr);

impl LongOctStr {
    /// Maximum payload length allowed by the wire format.
    pub const MAX_LENGTH: usize = (NON_VALUE_LENGTH - 1) as usize;

    /// The ZCL non-value.
    pub const NON_VALUE: Self = Self(None);

    /// Returns the octets, or `None` for the non-value.
    #[must_use]
    pub fn as_bytes(&self) -> Option<&[u8]> {
        self.0.as_ref().map(|octets| octets.as_slice())
    }
}

impl Default for LongOctStr {
    fn default() -> Self {
        Self(Some(ValueBytes::new()))
    }
}

impl TryFrom<&[u8]> for LongOctStr {
    type Error = ();

    fn try_from(bytes: &[u8]) -> Result<Self, Self::Error> {
        if bytes.len() > Self::MAX_LENGTH {
            return Err(());
        }
        read_bytes(bytes.iter().copied(), bytes.len())
            .map(|octets| Self(Some(octets)))
            .ok_or(())
    }
}

impl FromLeStream for LongOctStr {
    fn from_le_stream<I>(mut bytes: I) -> Option<Self>
    where
        I: Iterator<Item = u8>,
    {
        match u16::from_le_stream(&mut bytes)? {
            NON_VALUE_LENGTH => Some(Self::NON_VALUE),
            length => read_bytes(bytes, usize::from(length)).map(|octets| Self(Some(octets))),
        }
    }
}

impl ToLeStream for LongOctStr {
    type Iter = Chain<<u16 as ToLeStream>::Iter, <ValueBytes as IntoIterator>::IntoIter>;

    fn to_le_stream(self) -> Self::Iter {
        let length = self.0.as_ref().map_or(NON_VALUE_LENGTH, |octets| {
            u16::try_from(octets.len()).expect("validated long string length")
        });
        length.to_le_stream().chain(self.0.unwrap_or_default())
    }
}

#[cfg(feature = "serde")]
impl TryFrom<Option<ValueBytes>> for LongOctStr {
    type Error = &'static str;

    fn try_from(value: Option<ValueBytes>) -> Result<Self, Self::Error> {
        if value
            .as_ref()
            .is_some_and(|octets| octets.len() > Self::MAX_LENGTH)
        {
            return Err("long string exceeds the ZCL length limit");
        }
        Ok(Self(value))
    }
}

#[cfg(feature = "serde")]
impl From<LongOctStr> for Option<ValueBytes> {
    fn from(value: LongOctStr) -> Self {
        value.0
    }
}

impl LongString {
    /// The ZCL character-string non-value.
    pub const NON_VALUE: Self = Self(LongOctStr::NON_VALUE);

    /// Returns the encoded characters, or `None` for the non-value.
    #[must_use]
    pub fn as_bytes(&self) -> Option<&[u8]> {
        self.0.as_bytes()
    }

    /// Interprets the encoded characters as UTF-8.
    ///
    /// # Errors
    /// Returns an error if a present value contains invalid UTF-8.
    pub fn try_as_str(&self) -> Result<Option<&str>, Utf8Error> {
        self.as_bytes().map(from_utf8).transpose()
    }
}

impl TryFrom<&str> for LongString {
    type Error = ();

    fn try_from(text: &str) -> Result<Self, Self::Error> {
        LongOctStr::try_from(text.as_bytes()).map(Self)
    }
}

impl From<LongOctStr> for Type {
    fn from(value: LongOctStr) -> Self {
        Self::LongOctetString(value)
    }
}

impl TryFrom<Type> for LongOctStr {
    type Error = Type;

    fn try_from(value: Type) -> Result<Self, Self::Error> {
        if let Type::LongOctetString(value) = value {
            Ok(value)
        } else {
            Err(value)
        }
    }
}

impl From<LongString> for Type {
    fn from(value: LongString) -> Self {
        Self::LongString(value)
    }
}

impl TryFrom<Type> for LongString {
    type Error = Type;

    fn try_from(value: Type) -> Result<Self, Self::Error> {
        if let Type::LongString(value) = value {
            Ok(value)
        } else {
            Err(value)
        }
    }
}

fn read_bytes<I>(mut bytes: I, length: usize) -> Option<ValueBytes>
where
    I: Iterator<Item = u8>,
{
    let mut octets = ValueBytes::new();
    for _ in 0..length {
        push(&mut octets, bytes.next()?)?;
    }
    Some(octets)
}
