use zb_core::types::{Uint8, Uint16};
use zb_core::{Cluster, Direction};

use super::AddSceneResponse;
use crate::macros::zcl_command;
use crate::scenes::SceneData;

zcl_command! {
    /// Represents an `Add Scene` command.
    AddScene {
        { Cluster::Scenes } => Scenes;
        command_id: 0x00;
        direction: Direction::ClientToServer;
        response: AddSceneResponse;
        fields {
            group_id: Uint16,
            scene_id: Uint8,
            scene: SceneData,
        }

        getters {
            /// Returns the scene data. The transition time is measured in seconds.
            #[must_use]
            pub const fn scene(&self) -> &SceneData {
                &self.scene
            }
        }
    }
}
