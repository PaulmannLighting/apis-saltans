use core::str::Utf8Error;

use le_stream::{FromLeStream, ToLeStream};
use zb_core::types::{String, Uint8, Uint16};

use crate::frame::{MAX_NAME_CHARACTERS, NameValidation};

const AT_LEAST_ONE_CAPACITY: u8 = Uint8::MAX.into_inner();

const MAX_UTF8_NAME_OCTETS: usize = MAX_NAME_CHARACTERS * char::MAX_LEN_UTF8;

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

/// A group name in the peer's character encoding.
///
/// The frame carries only the octets. Use `validate_utf8` when the peer uses the default
/// encoding, or validate the name after decoding it with the peer's declared character set.
#[cfg_attr(
    feature = "serde",
    derive(serde::Serialize, serde::Deserialize),
    serde(try_from = "String", into = "String")
)]
#[derive(Clone, Debug, Default, Eq, Hash, Ord, PartialEq, PartialOrd, ToLeStream)]
pub struct GroupName(String);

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
    /// Creates a name from octets in the peer's declared character encoding.
    ///
    /// The caller checks the length after decoding with that character set.
    ///
    /// # Errors
    /// Returns an error for the ZCL string non-value.
    pub fn from_encoded(value: String) -> Result<Self, InvalidGroupName> {
        if value.is_non_value() {
            return Err(InvalidGroupName::NonValue);
        }
        Ok(Self(value))
    }

    /// Interprets the raw name as UTF-8.
    ///
    /// # Errors
    /// Returns a UTF-8 error if the name uses a different encoding.
    pub fn try_as_str(&self) -> Result<&str, Utf8Error> {
        self.0.try_as_str()
    }

    /// Checks the character limit when the peer uses UTF-8.
    ///
    /// # Errors
    /// Returns an error for invalid UTF-8 or more than sixteen characters.
    pub fn validate_utf8(&self) -> Result<&str, InvalidGroupName> {
        Self::checked_utf8(self.try_as_str()?)
    }

    fn checked_utf8(value: &str) -> Result<&str, InvalidGroupName> {
        if value.chars().take(MAX_NAME_CHARACTERS + 1).count() > MAX_NAME_CHARACTERS {
            return Err(InvalidGroupName::TooLong);
        }
        Ok(value)
    }

    /// Reads stored name octets in a peer-declared encoding.
    ///
    /// The caller checks the decoded character count.
    ///
    /// # Errors
    /// Returns an error for an invalid ZCL string, including the non-value.
    #[cfg(feature = "serde")]
    pub fn deserialize_encoded<'de, D>(deserializer: D) -> Result<Self, D::Error>
    where
        D: serde::Deserializer<'de>,
    {
        let encoded = serde::Deserialize::deserialize(deserializer)?;
        Self::from_encoded(encoded).map_err(serde::de::Error::custom)
    }

    pub(super) fn read_with_names<I>(bytes: I, names: NameValidation<'_>) -> Option<Self>
    where
        I: Iterator<Item = u8>,
    {
        let name = Self::from_encoded(String::from_le_stream(bytes)?).ok()?;
        names.accepts(name.as_bytes()).then_some(name)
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
        String::try_from(Self::checked_utf8(value)?)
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

impl From<GroupName> for String {
    fn from(value: GroupName) -> Self {
        value.0
    }
}

impl TryFrom<GroupName> for String<MAX_UTF8_NAME_OCTETS> {
    type Error = GroupName;

    fn try_from(value: GroupName) -> Result<Self, Self::Error> {
        value.0.try_resize_capacity().map_err(GroupName)
    }
}

impl FromLeStream for GroupName {
    fn from_le_stream<I>(bytes: I) -> Option<Self>
    where
        I: Iterator<Item = u8>,
    {
        Self::read_with_names(bytes, NameValidation::Utf8)
    }
}
