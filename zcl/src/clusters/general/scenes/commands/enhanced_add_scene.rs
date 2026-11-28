use le_stream::FromLeStream;
use zb_core::types::{Uint8, Uint16};
use zb_core::{Cluster, Direction};

use super::EnhancedAddSceneResponse;
use crate::frame::NameValidation;
use crate::macros::zcl_command;
use crate::scenes::SceneData;

zcl_command! {
    /// Represents an `Enhanced Add Scene` command.
    EnhancedAddScene {
        { Cluster::Scenes } => Scenes;
        command_id: 0x40;
        direction: Direction::ClientToServer;
        response: EnhancedAddSceneResponse;
        fields {
            group_id: Uint16,
            scene_id: Uint8,
            scene: SceneData,
        }

        getters {
            /// Returns the scene data. The transition time is measured in deciseconds.
            #[must_use]
            pub const fn scene(&self) -> &SceneData {
                &self.scene
            }
        }

        from_le_stream {
            fn from_le_stream<I>(bytes: I) -> Option<Self>
            where
                I: Iterator<Item = u8>,
            {
                Self::read_with_names(bytes, NameValidation::Utf8)
            }
        }
    }
}

impl EnhancedAddScene {
    pub(crate) fn read_with_names<I>(mut bytes: I, names: NameValidation<'_>) -> Option<Self>
    where
        I: Iterator<Item = u8>,
    {
        let group_id = Uint16::from_le_stream(&mut bytes)?;
        let scene_id = Uint8::from_le_stream(&mut bytes)?;
        let scene = SceneData::read_with_names(bytes, names)?;
        Some(Self::new(group_id, scene_id, scene))
    }
}
