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

        constructor {
            /// Creates a new command payload.
            #[must_use]
            pub const fn new(group_id: Uint16, group_name: GroupName) -> Self {
                Self { group_id, group_name }
            }

            /// Creates a command from a name that needs validation.
            ///
            /// # Errors
            /// Returns an error if the supplied group name is invalid.
            pub fn try_new<T>(group_id: Uint16, group_name: T) -> Result<Self, T::Error>
            where
                T: TryInto<GroupName>,
            {
                Ok(Self::new(group_id, group_name.try_into()?))
            }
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
