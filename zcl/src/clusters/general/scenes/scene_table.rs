use core::iter::from_fn;
use core::str::Utf8Error;

use chrono::Duration;
use le_stream::{FromLeStream, ToLeStream};
use zb_core::types::{String, Uint8, Uint16};

pub use self::extension_field_sets::{ExtensionFieldSets, ExtensionFieldSetsError};
pub use self::scene_table_extension::SceneTableExtension;

mod extension_field_sets;
mod scene_table_extension;

/// Scene table entry.
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[derive(Clone, Debug, Eq, Hash, PartialEq, ToLeStream)]
pub struct SceneTable {
    group_id: Uint16,
    scene_id: Uint8,
    scene_name: String<16>,
    transition_time: Uint16,
    extension_field_sets: ExtensionFieldSets,
    transition_time100ms: Uint8, // TODO: Limit to 0x00..0x09.
}

impl SceneTable {
    /// Creates a new `SceneTable` entry.
    ///
    /// TODO:
    /// - Validate that `transition_time100ms` is in the range 0x00..0x09.
    #[must_use]
    pub const fn new(
        group_id: Uint16,
        scene_id: Uint8,
        scene_name: String<16>,
        transition_time: Uint16,
        extension_field_sets: ExtensionFieldSets,
        transition_time100ms: Uint8,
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

    /// Returns the transition time.
    #[must_use]
    pub fn transition_time(&self) -> Option<Duration> {
        Option::<u16>::from(self.transition_time)
            .map(|seconds| Duration::seconds(i64::from(seconds)))
    }

    /// Returns the extension field sets.
    #[must_use]
    pub fn extension_field_sets(&self) -> &[SceneTableExtension] {
        self.extension_field_sets.as_slice()
    }

    /// Returns the transition time in 100ms units.
    #[must_use]
    pub fn transition_time100ms(&self) -> Option<Duration> {
        Option::<u8>::from(self.transition_time100ms)
            .map(|hundred_ms| Duration::milliseconds(i64::from(hundred_ms) * 100))
    }
}

impl FromLeStream for SceneTable {
    fn from_le_stream<I>(mut bytes: I) -> Option<Self>
    where
        I: Iterator<Item = u8>,
    {
        let group_id = Uint16::from_le_stream(&mut bytes)?;
        let scene_id = Uint8::from_le_stream(&mut bytes)?;
        let scene_name = String::from_le_stream(&mut bytes)?;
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
            transition_time100ms: Uint8::new(last),
        })
    }
}
