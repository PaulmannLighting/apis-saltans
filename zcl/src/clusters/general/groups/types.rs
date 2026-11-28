use core::str::Utf8Error;

use le_stream::{FromLeStream, ToLeStream};
use zb_core::types::{String, Uint8, Uint16};

const AT_LEAST_ONE_CAPACITY: u8 = Uint8::MAX.into_inner();

const MAX_NAME_CHARACTERS: usize = 16;
const MAX_UTF8_CHARACTER_OCTETS: usize = 4;
const MAX_NAME_OCTETS: usize = MAX_NAME_CHARACTERS * MAX_UTF8_CHARACTER_OCTETS;

/// Remaining capacity of a device's group table.
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[derive(Clone, Copy, Debug, Eq, Hash, Ord, PartialEq, PartialOrd)]
pub enum Capacity {
    /// A concrete number of further groups that may be added.
    Remaining(u8),

    /// At least one further group may be added.
    AtLeastOne,
}

impl Capacity {
    /// Convert a raw ZCL capacity field into a capacity value.
    ///
    /// Returns [`None`] for [`Uint8::NONE`].
    #[must_use]
    pub const fn from_uint8(capacity: Uint8) -> Option<Self> {
        match capacity.as_option() {
            Some(AT_LEAST_ONE_CAPACITY) => Some(Self::AtLeastOne),
            Some(capacity) => Some(Self::Remaining(capacity)),
            None => None,
        }
    }
}

/// A list of group IDs.
pub type GroupList = heapless::Vec<Uint16, { Uint8::MAX.into_inner() as usize }, u8>;

/// A group name encoded using the default ZCL UTF-8 character set.
#[cfg_attr(
    feature = "serde",
    derive(serde::Serialize, serde::Deserialize),
    serde(try_from = "String<MAX_NAME_OCTETS>", into = "String<MAX_NAME_OCTETS>")
)]
#[derive(Clone, Debug, Default, Eq, Hash, Ord, PartialEq, PartialOrd, ToLeStream)]
pub struct GroupName(String<MAX_NAME_OCTETS>);

/// A group name is not valid UTF-8 or exceeds the ZCL name limit.
#[derive(Clone, Copy, Debug, Eq, PartialEq, thiserror::Error)]
pub enum InvalidGroupName {
    /// The string carries a ZCL non-value instead of a name.
    #[error("group name is unavailable")]
    NonValue,

    /// The string contains bytes outside the default UTF-8 encoding.
    #[error("group name is not UTF-8: {0}")]
    InvalidEncoding(#[from] Utf8Error),

    /// The name exceeds 16 characters.
    #[error("group name exceeds 16 characters")]
    TooLong,
}

impl GroupName {
    /// Returns the group name.
    #[must_use]
    pub fn as_str(&self) -> &str {
        self.0.try_as_str().expect("validated UTF-8 group name")
    }

    /// Returns the encoded characters.
    #[must_use]
    pub fn as_bytes(&self) -> &[u8] {
        self.0.as_ref()
    }
}

impl TryFrom<&str> for GroupName {
    type Error = InvalidGroupName;

    fn try_from(value: &str) -> Result<Self, Self::Error> {
        if value.chars().count() > MAX_NAME_CHARACTERS {
            return Err(InvalidGroupName::TooLong);
        }
        String::try_from(value)
            .map(Self)
            .map_err(|()| InvalidGroupName::TooLong)
    }
}

impl<const CAPACITY: usize> TryFrom<String<CAPACITY>> for GroupName {
    type Error = InvalidGroupName;

    fn try_from(value: String<CAPACITY>) -> Result<Self, Self::Error> {
        if value.is_non_value() {
            return Err(InvalidGroupName::NonValue);
        }
        Self::try_from(value.try_as_str()?)
    }
}

impl From<GroupName> for String<MAX_NAME_OCTETS> {
    fn from(value: GroupName) -> Self {
        value.0
    }
}

impl FromLeStream for GroupName {
    fn from_le_stream<I>(bytes: I) -> Option<Self>
    where
        I: Iterator<Item = u8>,
    {
        Self::try_from(String::<MAX_NAME_OCTETS>::from_le_stream(bytes)?).ok()
    }
}
