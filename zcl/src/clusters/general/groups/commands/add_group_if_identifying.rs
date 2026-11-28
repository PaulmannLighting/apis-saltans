use le_stream::FromLeStream;
use zb_core::types::Uint16;
use zb_core::{Cluster, Direction};

use crate::frame::NameValidation;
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
            #[cfg_attr(feature = "serde", serde(deserialize_with = "GroupName::deserialize_encoded"))]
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

impl AddGroupIfIdentifying {
    pub(crate) fn read_with_names<I>(mut bytes: I, names: NameValidation<'_>) -> Option<Self>
    where
        I: Iterator<Item = u8>,
    {
        let group_id = Uint16::from_le_stream(&mut bytes)?;
        let group_name = GroupName::read_with_names(bytes, names)?;
        Some(Self {
            group_id,
            group_name,
        })
    }
}
