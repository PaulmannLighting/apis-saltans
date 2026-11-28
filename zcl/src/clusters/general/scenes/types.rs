use core::str::Utf8Error;

use le_stream::{FromLeStream, ToLeStream};
use zb_core::types::{String, Uint8, Uint16};

use super::{ExtensionFieldSets, SceneTableExtension};

const MAX_NAME_CHARACTERS: usize = 16;
const LEGACY_NAME_OCTETS: usize = 16;

/// A list of scene IDs.
pub type SceneList = heapless::Vec<Uint8, { u8::MAX as usize }, u8>;

/// A scene name in the peer's character encoding.
#[cfg_attr(
    feature = "serde",
    derive(serde::Serialize, serde::Deserialize),
    serde(transparent)
)]
#[derive(Clone, Debug, Default, Eq, Hash, Ord, PartialEq, PartialOrd, FromLeStream, ToLeStream)]
pub struct SceneName(String);

/// A UTF-8 scene name exceeds the 16-character limit.
#[derive(Clone, Copy, Debug, Eq, PartialEq, thiserror::Error)]
#[error("scene name exceeds 16 characters")]
pub struct InvalidSceneName;

impl SceneName {
    /// Creates a name from octets in the peer's declared character encoding.
    #[must_use]
    pub const fn from_encoded(name: String) -> Self {
        Self(name)
    }

    /// Returns the encoded name or `None` for the ZCL non-value.
    #[must_use]
    pub fn as_bytes(&self) -> Option<&[u8]> {
        self.0.as_bytes()
    }

    /// Returns whether the name carries the ZCL string non-value.
    #[must_use]
    pub const fn is_non_value(&self) -> bool {
        self.0.is_non_value()
    }

    pub(super) fn valid_utf8_name(&self) -> bool {
        self.try_as_str().is_ok_and(Self::fits_utf8)
    }

    fn fits_utf8(text: &str) -> bool {
        text.chars().take(MAX_NAME_CHARACTERS + 1).count() <= MAX_NAME_CHARACTERS
    }

    /// Interprets the encoded name as UTF-8.
    ///
    /// # Errors
    /// Returns an error if the encoded bytes are invalid UTF-8.
    pub fn try_as_str(&self) -> Result<&str, Utf8Error> {
        self.0.try_as_str()
    }
}

impl TryFrom<&str> for SceneName {
    type Error = InvalidSceneName;

    fn try_from(value: &str) -> Result<Self, Self::Error> {
        if !Self::fits_utf8(value) {
            return Err(InvalidSceneName);
        }
        String::try_from(value)
            .map(Self)
            .map_err(|()| InvalidSceneName)
    }
}

impl From<String<LEGACY_NAME_OCTETS>> for SceneName {
    fn from(value: String<LEGACY_NAME_OCTETS>) -> Self {
        Self(value.widen())
    }
}

/// The transition, name, and cluster attributes of a scene.
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[derive(Clone, Debug, Eq, Hash, Ord, PartialEq, PartialOrd, FromLeStream, ToLeStream)]
pub struct SceneData {
    transition_time: Uint16,
    scene_name: SceneName,
    extension_field_sets: ExtensionFieldSets,
}

impl SceneData {
    /// Creates scene data. Standard commands measure transition time in seconds and enhanced
    /// commands measure it in deciseconds.
    #[must_use]
    pub fn new<T>(
        transition_time: Uint16,
        scene_name: T,
        extension_field_sets: ExtensionFieldSets,
    ) -> Self
    where
        T: Into<SceneName>,
    {
        Self {
            transition_time,
            scene_name: scene_name.into(),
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
