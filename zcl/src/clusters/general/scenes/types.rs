use core::cmp::Ordering;
use core::hash::{Hash, Hasher};
use core::str::{Utf8Error, from_utf8};

use either::Either;
use le_stream::{FromLeStream, ToLeStream};
use zb_core::types::{String, Uint8, Uint16};

use super::{ExtensionFieldSets, SceneTableExtension};
use crate::frame::{MAX_NAME_CHARACTERS, NameValidation};

pub(super) const LEGACY_NAME_OCTETS: usize = 16;

/// A list of scene IDs.
pub type SceneList = heapless::Vec<Uint8, { u8::MAX as usize }, u8>;

/// A scene name in the peer's character encoding.
#[derive(Clone, Debug)]
pub struct SceneName(NameStorage);

#[allow(
    variant_size_differences,
    clippy::large_enum_variant,
    reason = "the short form supports const constructors and both forms work without allocation"
)]
#[derive(Clone, Debug)]
enum NameStorage {
    Short(String<LEGACY_NAME_OCTETS>),

    Full(String),
}

/// A UTF-8 scene name exceeds the 16-character limit.
#[derive(Clone, Copy, Debug, Eq, PartialEq, thiserror::Error)]
#[error("scene name exceeds 16 characters")]
pub struct InvalidSceneName;

impl SceneName {
    /// Creates a name from octets in the peer's declared character encoding.
    #[must_use]
    pub const fn from_encoded(name: String) -> Self {
        Self(NameStorage::Full(name))
    }

    pub(super) const fn from_short(name: String<LEGACY_NAME_OCTETS>) -> Self {
        Self(NameStorage::Short(name))
    }

    /// Returns the encoded name or `None` for the ZCL non-value.
    #[must_use]
    pub fn as_bytes(&self) -> Option<&[u8]> {
        match &self.0 {
            NameStorage::Short(name) => name.as_bytes(),
            NameStorage::Full(name) => name.as_bytes(),
        }
    }

    /// Returns the number of encoded octets, or zero for the non-value.
    #[must_use]
    pub fn len(&self) -> usize {
        self.as_ref().len()
    }

    /// Returns whether the name carries an empty string.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.as_bytes().is_some_and(<[u8]>::is_empty)
    }

    /// Returns whether the name carries the ZCL string non-value.
    #[must_use]
    pub const fn is_non_value(&self) -> bool {
        match &self.0 {
            NameStorage::Short(name) => name.is_non_value(),
            NameStorage::Full(name) => name.is_non_value(),
        }
    }

    fn validated(value: String, names: NameValidation<'_>) -> Option<Self> {
        value
            .as_bytes()
            .is_none_or(|bytes| names.accepts(bytes))
            .then_some(Self::from_encoded(value))
    }

    pub(super) fn read_with_names<I>(bytes: I, names: NameValidation<'_>) -> Option<Self>
    where
        I: Iterator<Item = u8>,
    {
        Self::validated(String::from_le_stream(bytes)?, names)
    }

    /// Reads stored name octets in a peer-declared encoding.
    ///
    /// The caller checks the decoded character count.
    ///
    /// # Errors
    /// Returns an error if the ZCL string representation is invalid.
    #[cfg(feature = "serde")]
    pub fn deserialize_encoded<'de, D>(deserializer: D) -> Result<Self, D::Error>
    where
        D: serde::Deserializer<'de>,
    {
        serde::Deserialize::deserialize(deserializer).map(Self::from_encoded)
    }

    fn fits_utf8(text: &str) -> bool {
        text.chars().take(MAX_NAME_CHARACTERS + 1).count() <= MAX_NAME_CHARACTERS
    }

    /// Interprets the encoded name as UTF-8.
    ///
    /// # Errors
    /// Returns an error if the encoded bytes are invalid UTF-8.
    pub fn try_as_str(&self) -> Result<&str, Utf8Error> {
        from_utf8(self.as_bytes().unwrap_or_default())
    }
}

impl TryFrom<&str> for SceneName {
    type Error = InvalidSceneName;

    fn try_from(value: &str) -> Result<Self, Self::Error> {
        if !Self::fits_utf8(value) {
            return Err(InvalidSceneName);
        }
        String::try_from(value)
            .map(Self::from_encoded)
            .map_err(|()| InvalidSceneName)
    }
}

impl From<String<LEGACY_NAME_OCTETS>> for SceneName {
    fn from(value: String<LEGACY_NAME_OCTETS>) -> Self {
        Self::from_short(value)
    }
}

impl AsRef<[u8]> for SceneName {
    fn as_ref(&self) -> &[u8] {
        self.as_bytes().unwrap_or_default()
    }
}

impl Default for SceneName {
    fn default() -> Self {
        Self::from_short(String::default())
    }
}

impl PartialEq for SceneName {
    fn eq(&self, other: &Self) -> bool {
        self.as_bytes() == other.as_bytes()
    }
}

impl Eq for SceneName {}

impl PartialOrd for SceneName {
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}

impl Ord for SceneName {
    fn cmp(&self, other: &Self) -> Ordering {
        self.as_bytes().cmp(&other.as_bytes())
    }
}

impl Hash for SceneName {
    fn hash<H>(&self, state: &mut H)
    where
        H: Hasher,
    {
        self.as_bytes().hash(state);
    }
}

impl FromLeStream for SceneName {
    fn from_le_stream<I>(bytes: I) -> Option<Self>
    where
        I: Iterator<Item = u8>,
    {
        Self::read_with_names(bytes, NameValidation::Utf8)
    }
}

impl ToLeStream for SceneName {
    type Iter =
        Either<<String<LEGACY_NAME_OCTETS> as ToLeStream>::Iter, <String as ToLeStream>::Iter>;

    fn to_le_stream(self) -> Self::Iter {
        match self.0 {
            NameStorage::Short(name) => Either::Left(name.to_le_stream()),
            NameStorage::Full(name) => Either::Right(name.to_le_stream()),
        }
    }
}

#[cfg(feature = "serde")]
impl serde::Serialize for SceneName {
    fn serialize<S>(&self, serializer: S) -> Result<S::Ok, S::Error>
    where
        S: serde::Serializer,
    {
        match &self.0 {
            NameStorage::Short(name) => name.serialize(serializer),
            NameStorage::Full(name) => name.serialize(serializer),
        }
    }
}

#[cfg(feature = "serde")]
impl<'de> serde::Deserialize<'de> for SceneName {
    fn deserialize<D>(deserializer: D) -> Result<Self, D::Error>
    where
        D: serde::Deserializer<'de>,
    {
        let value = String::deserialize(deserializer)?;
        Self::validated(value, NameValidation::Utf8)
            .ok_or_else(|| serde::de::Error::custom("invalid UTF-8 ZCL scene name"))
    }
}

/// The transition, name, and cluster attributes of a scene.
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[derive(Clone, Debug, Eq, Hash, Ord, PartialEq, PartialOrd, ToLeStream)]
pub struct SceneData {
    transition_time: Uint16,
    #[cfg_attr(
        feature = "serde",
        serde(deserialize_with = "SceneName::deserialize_encoded")
    )]
    scene_name: SceneName,
    extension_field_sets: ExtensionFieldSets,
}

impl SceneData {
    /// Creates scene data. Standard commands measure transition time in seconds and enhanced
    /// commands measure it in deciseconds.
    #[must_use]
    pub const fn new(
        transition_time: Uint16,
        scene_name: String<LEGACY_NAME_OCTETS>,
        extension_field_sets: ExtensionFieldSets,
    ) -> Self {
        Self::new_with_name(
            transition_time,
            SceneName::from_short(scene_name),
            extension_field_sets,
        )
    }

    /// Creates scene data with a name that can contain multibyte characters.
    #[must_use]
    pub const fn new_with_name(
        transition_time: Uint16,
        scene_name: SceneName,
        extension_field_sets: ExtensionFieldSets,
    ) -> Self {
        Self {
            transition_time,
            scene_name,
            extension_field_sets,
        }
    }

    /// Returns the transition time in the units used by the command.
    #[must_use]
    pub const fn transition_time(&self) -> Uint16 {
        self.transition_time
    }

    /// Returns the scene name.
    #[must_use]
    pub const fn scene_name(&self) -> &SceneName {
        &self.scene_name
    }

    /// Returns the stored scene attributes.
    #[must_use]
    pub fn extension_field_sets(&self) -> &[SceneTableExtension] {
        self.extension_field_sets.as_slice()
    }
}

impl SceneData {
    pub(super) fn read_with_names<I>(bytes: I, names: NameValidation<'_>) -> Option<Self>
    where
        I: Iterator<Item = u8>,
    {
        Self::read_with_extension_policy(bytes, names, false)
    }

    pub(super) fn read_with_extension_policy<I>(
        mut bytes: I,
        names: NameValidation<'_>,
        allow_truncated_color: bool,
    ) -> Option<Self>
    where
        I: Iterator<Item = u8>,
    {
        let transition_time = Uint16::from_le_stream(&mut bytes)?;
        let scene_name = SceneName::read_with_names(&mut bytes, names)?;
        let extension_field_sets = ExtensionFieldSets::read(bytes, allow_truncated_color)?;
        Some(Self::new_with_name(
            transition_time,
            scene_name,
            extension_field_sets,
        ))
    }
}

impl FromLeStream for SceneData {
    fn from_le_stream<I>(bytes: I) -> Option<Self>
    where
        I: Iterator<Item = u8>,
    {
        Self::read_with_names(bytes, NameValidation::Utf8)
    }
}
