use zb_core::types::Uint16;
use zb_core::{Cluster, Direction};

use crate::global::default_response::DefaultResponse;
use crate::groups::GroupName;
use crate::macros::zcl_command;

zcl_command! {
    /// Command to add a group to the device's group table if the device is currently identifying.
    AddGroupIfIdentifying {
        { Cluster::Groups } => Groups;
        command_id: 0x05;
        direction: Direction::ClientToServer;
        response: DefaultResponse;
        fields {
            group_id: Uint16,
            group_name: GroupName,
        }

        getters {
            /// Returns the identifier of the group to be added.
            #[must_use]
            pub const fn group_id(&self) -> Uint16 {
                self.group_id
            }

            /// Returns the name of the group to be added.
            #[must_use]
            pub const fn group_name(&self) -> &GroupName {
                &self.group_name
            }
        }
    }
}
