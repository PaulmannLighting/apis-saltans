use zb_core::types::{Uint8, Uint16};
use zb_core::{Cluster, Direction};

use crate::macros::zcl_command;

zcl_command! {
    /// Represents a `Recall Scene` command.
    RecallScene {
        { Cluster::Scenes } => Scenes;
        command_id: 0x05;
        direction: Direction::ClientToServer;
        fields {
            group_id: Uint16,
            scene_id: Uint8,
            transition_time: Option<Uint16>,
        }

        getters {
            /// Returns the transition override in deciseconds if the field was present.
            /// An omitted field or a ZCL non-value selects the scene’s stored transition.
            #[must_use]
            pub const fn transition_time(&self) -> Option<Uint16> {
                self.transition_time
            }
        }

        from_le_stream {
            fn from_le_stream<I>(mut bytes: I) -> Option<Self>
            where
                I: Iterator<Item = u8>,
            {
                let group_id = Uint16::from_le_stream(&mut bytes)?;
                let scene_id = Uint8::from_le_stream(&mut bytes)?;
                let transition_time = match bytes.next() {
                    Some(low) => Some(Uint16::new(u16::from_le_bytes([low, bytes.next()?]))),
                    None => None,
                };
                bytes.next().is_none().then(|| Self::new(group_id, scene_id, transition_time))
            }
        }
    }
}
