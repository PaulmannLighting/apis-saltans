use core::iter::from_fn;
use core::str::Utf8Error;
use core::time::Duration;

use le_stream::{FromLeStream, ToLeStream};
use zb_core::constants::DECI_SECONDS_PER_MILLISECOND;
use zb_core::types::{String, Uint8, Uint16};

pub use self::extension_field_sets::{ExtensionFieldSets, ExtensionFieldSetsError};
pub use self::scene_table_extension::SceneTableExtension;
use super::SceneName;
use super::types::LEGACY_NAME_OCTETS;
use crate::NameDecoder;
use crate::frame::NameValidation;

mod extension_field_sets;
mod scene_table_extension;

const MAX_TRANSITION_FRACTION: u8 = 9;

/// Scene table entry.
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[derive(Clone, Debug, Eq, Hash, PartialEq, ToLeStream)]
pub struct SceneTable {
    group_id: Uint16,
    scene_id: Uint8,
    #[cfg_attr(
        feature = "serde",
        serde(deserialize_with = "SceneName::deserialize_encoded")
    )]
    scene_name: SceneName,
    transition_time: Uint16,
    extension_field_sets: ExtensionFieldSets,
    transition_time100ms: SceneTransitionFraction,
}

/// The fractional transition time of a stored scene, in tenths of a second.
#[cfg_attr(
    feature = "serde",
    derive(serde::Serialize, serde::Deserialize),
    serde(try_from = "u8", into = "u8")
)]
#[derive(Clone, Copy, Debug, Default, Eq, Hash, PartialEq, ToLeStream)]
pub struct SceneTransitionFraction(u8);

impl TryFrom<u8> for SceneTransitionFraction {
    type Error = u8;

    fn try_from(value: u8) -> Result<Self, Self::Error> {
        if value <= MAX_TRANSITION_FRACTION {
            Ok(Self(value))
        } else {
            Err(value)
        }
    }
}

impl From<SceneTransitionFraction> for u8 {
    fn from(value: SceneTransitionFraction) -> Self {
        value.0
    }
}

impl SceneTable {
    /// Reads a scene table entry using the peer's declared name encoding.
    ///
    /// Keeps the original name octets and validates the 16-character limit. Returns `None`
    /// for a malformed entry or invalid name. The [`FromLeStream`] implementation uses UTF-8.
    pub fn from_le_stream_with_name_decoder<I>(bytes: I, decoder: &dyn NameDecoder) -> Option<Self>
    where
        I: Iterator<Item = u8>,
    {
        Self::read_with_names(bytes, NameValidation::Peer(decoder))
    }

    /// Creates a new `SceneTable` entry.
    #[must_use]
    pub const fn new(
        group_id: Uint16,
        scene_id: Uint8,
        scene_name: String<LEGACY_NAME_OCTETS>,
        transition_time: Uint16,
        extension_field_sets: ExtensionFieldSets,
        transition_time100ms: SceneTransitionFraction,
    ) -> Self {
        Self::new_with_name(
            group_id,
            scene_id,
            SceneName::from_short(scene_name),
            transition_time,
            extension_field_sets,
            transition_time100ms,
        )
    }

    /// Creates a scene table entry with a name that can contain multibyte characters.
    #[must_use]
    pub const fn new_with_name(
        group_id: Uint16,
        scene_id: Uint8,
        scene_name: SceneName,
        transition_time: Uint16,
        extension_field_sets: ExtensionFieldSets,
        transition_time100ms: SceneTransitionFraction,
    ) -> Self {
        Self {
            group_id,
            scene_id,
            scene_name,
            transition_time,
            extension_field_sets,
            transition_time100ms,
        }
    }

    /// Returns the group ID.
    #[must_use]
    pub fn group_id(&self) -> Option<u16> {
        self.group_id.into()
    }

    /// Returns the scene ID.
    #[must_use]
    pub fn scene_id(&self) -> Option<u8> {
        self.scene_id.into()
    }

    /// Returns the scene name.
    ///
    /// # Errors
    ///
    /// Returns an error if the scene name is not valid UTF-8.
    pub fn scene_name(&self) -> Result<&str, Utf8Error> {
        self.scene_name.try_as_str()
    }

    /// Returns the name octets in the peer's original character encoding.
    #[must_use]
    pub fn scene_name_raw(&self) -> Option<&[u8]> {
        self.scene_name.as_bytes()
    }

    /// Returns the whole-second transition time if present.
    #[must_use]
    pub fn transition_time(&self) -> Option<Duration> {
        Option::<u16>::from(self.transition_time)
            .map(|seconds| Duration::from_secs(u64::from(seconds)))
    }

    /// Returns the extension field sets.
    #[must_use]
    pub fn extension_field_sets(&self) -> &[SceneTableExtension] {
        self.extension_field_sets.as_slice()
    }

    /// Returns the fractional transition time encoded in 100 ms units.
    #[must_use]
    pub fn transition_time100ms(&self) -> Option<Duration> {
        let milliseconds = u64::from(self.transition_time100ms.0) * DECI_SECONDS_PER_MILLISECOND;
        Some(Duration::from_millis(milliseconds))
    }
    fn read_with_names<I>(mut bytes: I, names: NameValidation<'_>) -> Option<Self>
    where
        I: Iterator<Item = u8>,
    {
        let group_id = Uint16::from_le_stream(&mut bytes)?;
        let scene_id = Uint8::from_le_stream(&mut bytes)?;
        let scene_name = SceneName::read_with_names(&mut bytes, names)?;
        let transition_time = Uint16::from_le_stream(&mut bytes)?;

        // The final transition byte follows the unprefixed extension field sets.
        let mut last = bytes.next()?;
        let extension_field_sets = ExtensionFieldSets::from_le_stream(from_fn(|| {
            bytes.next().map(|next| core::mem::replace(&mut last, next))
        }))?;

        Some(Self {
            group_id,
            scene_id,
            scene_name,
            transition_time,
            extension_field_sets,
            transition_time100ms: SceneTransitionFraction::try_from(last).ok()?,
        })
    }
}

impl FromLeStream for SceneTable {
    fn from_le_stream<I>(bytes: I) -> Option<Self>
    where
        I: Iterator<Item = u8>,
    {
        Self::read_with_names(bytes, NameValidation::Utf8)
    }
}
