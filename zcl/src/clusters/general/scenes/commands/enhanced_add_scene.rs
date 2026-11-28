use zb_core::types::{Uint8, Uint16};
use zb_core::{Cluster, Direction};

use super::EnhancedAddSceneResponse;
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
    }
}
