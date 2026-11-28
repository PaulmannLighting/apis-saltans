use core::str::Utf8Error;

use le_stream::FromLeStream;
use zb_core::types::Uint16;
use zb_core::{Cluster, Direction, GroupId};

use super::AddGroupResponse;
use crate::frame::NameValidation;
use crate::groups::GroupName;
use crate::macros::zcl_command;

zcl_command! {
    /// Command to add a group to the device's group table.
    AddGroup {
        { Cluster::Groups } => Groups;
        command_id: 0x00;
        direction: Direction::ClientToServer;
        response: AddGroupResponse;
        fields {
            /// The identifier of the group to be added.
            group_id: Uint16,
            /// The name of the group to be added, if supported.
            #[cfg_attr(feature = "serde", serde(deserialize_with = "GroupName::deserialize_encoded"))]
            group_name: GroupName,
        }

        constructor {
            /// Creates a new command payload.
            #[must_use]
            pub const fn new(group_id: GroupId, group_name: GroupName) -> Self {
                Self {
                    group_id: Uint16::new(group_id.as_u16()),
                    group_name,
                }
            }

            /// Creates a command from a name that needs validation.
            ///
            /// # Errors
            /// Returns an error if the supplied group name is invalid.
            pub fn try_new<T>(group_id: GroupId, group_name: T) -> Result<Self, T::Error>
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

            /// Interprets the group name as UTF-8.
            ///
            /// # Errors
            /// Returns an error if the name uses a different encoding.
            pub fn group_name(&self) -> Result<&str, Utf8Error> {
                self.group_name.try_as_str()
            }

            /// Returns the raw bytes of the group name.
            #[must_use]
            pub fn group_name_raw(&self) -> &[u8] {
                self.group_name.as_bytes()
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

impl AddGroup {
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
