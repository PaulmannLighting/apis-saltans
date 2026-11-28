//! Owned storage for ZCL commands.

use alloc::boxed::Box;
use alloc::vec::Vec;

#[cfg(test)]
mod tests;

/// Owned sequence of command records.
pub type Records<T> = Box<[T]>;

/// Owned sequence of attribute IDs.
pub type AttributeIds = Box<[u16]>;
/// Owned sequence of command IDs.
pub type CommandIds = Box<[u8]>;
/// Owned sequence of structured selector indexes.
pub type Indexes = Box<[u16]>;
/// Owned bytes of an OTA image block.
pub type ImageData = Box<[u8]>;
/// The attributes in scene extension field sets.
pub type Extensions = Vec<crate::scenes::SceneTableExtension>;
/// Encoded bytes of an analog reporting threshold.
pub type ReportableChange = bytes::Bytes;
/// Owned command payload bytes.
pub type Payload = bytes::Bytes;
/// Boxed command or attribute value.
pub type Owned<T> = Box<T>;
/// Temporary serialization bytes for fixed-size protocol payloads.
pub type WireBytes = Vec<u8>;

/// A storage capacity error retained for compatibility.
#[derive(Clone, Copy, Debug, Eq, PartialEq, thiserror::Error)]
#[error("ZCL collection capacity exceeded: {capacity} elements")]
pub struct CapacityError {
    /// The capacity of the collection that reported the error.
    pub capacity: usize,
}

pub(crate) fn own<T>(value: T) -> Owned<T> {
    Box::new(value)
}

#[expect(clippy::boxed_local, reason = "consume the boxed public API")]
pub(crate) fn unpack<T>(value: Owned<T>) -> T {
    *value
}

#[cfg(feature = "serde")]
pub(crate) fn deserialize_non_empty_records<'de, D, T>(
    deserializer: D,
) -> Result<Records<T>, D::Error>
where
    D: serde::Deserializer<'de>,
    T: serde::Deserialize<'de>,
{
    let records: Records<T> = serde::Deserialize::deserialize(deserializer)?;
    (!records.is_empty())
        .then_some(records)
        .ok_or_else(|| serde::de::Error::custom("a ZCL attribute request needs records"))
}

#[cfg(test)]
pub(crate) fn test_records<T, I>(items: I) -> Records<T>
where
    I: IntoIterator<Item = T>,
{
    items.into_iter().collect()
}

#[cfg(test)]
pub(crate) fn test_image_data<I>(items: I) -> ImageData
where
    I: IntoIterator<Item = u8>,
{
    items.into_iter().collect()
}
