use le_stream::{FromLeStream, ToLeStream};
use zb_core::types::{String, Uint8, Uint16};

use super::{ExtensionFieldSets, SceneTableExtension};

/// A list of scene IDs.
pub type SceneList = heapless::Vec<Uint8, { u8::MAX as usize }, u8>;

/// The transition, name, and cluster attributes of a scene.
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[derive(Clone, Debug, Eq, Hash, Ord, PartialEq, PartialOrd, FromLeStream, ToLeStream)]
pub struct SceneData {
    transition_time: Uint16,
    scene_name: String<16>,
    extension_field_sets: ExtensionFieldSets,
}

impl SceneData {
    /// Creates scene data. Standard commands measure transition time in seconds and enhanced
    /// commands measure it in deciseconds.
    #[must_use]
    pub const fn new(
        transition_time: Uint16,
        scene_name: String<16>,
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
    pub const fn scene_name(&self) -> &String<16> {
        &self.scene_name
    }

    /// Returns the stored scene attributes.
    #[must_use]
    pub fn extension_field_sets(&self) -> &[SceneTableExtension] {
        self.extension_field_sets.as_slice()
    }
}
