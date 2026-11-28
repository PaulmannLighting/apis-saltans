use zb_core::types::{Uint8, Uint16};
use zb_core::{Cluster, Direction};

use crate::Status;
use crate::macros::zcl_command;
use crate::scenes::SceneList;

#[cfg(feature = "serde")]
#[derive(serde::Deserialize)]
#[serde(rename = "GetSceneMembershipResponse")]
struct MembershipResponseFields {
    status: u8,
    capacity: u8,
    group_id: Uint16,
    scene_list: Option<SceneList>,
}

zcl_command! {
    /// Represents a `Get Scene Membership Response` command.
    #[cfg_attr(feature = "serde", serde(try_from = "MembershipResponseFields"))]
    GetSceneMembershipResponse {
        { Cluster::Scenes } => Scenes;
        command_id: 0x06;
        direction: Direction::ServerToClient;
        disable_default_response: true;
        fields {
            status: u8,
            capacity: u8,
            group_id: Uint16,
            scene_list: Option<SceneList>,
        }

        constructor {
            /// Creates a successful reply with the reported capacity and scene IDs.
            #[must_use]
            pub fn new(capacity: u8, group_id: Uint16, scene_list: SceneList) -> Self {
                Self { status: Status::Success.into(), capacity, group_id, scene_list: Some(scene_list) }
            }

            /// Creates a failed reply from a raw status code.
            #[must_use]
            pub fn failure(status: u8, capacity: u8, group_id: Uint16) -> Option<Self> {
                (status != u8::from(Status::Success))
                    .then_some(Self { status, capacity, group_id, scene_list: None })
            }
        }

        getters {
            /// Returns the command status.
            /// # Errors
            /// Returns the raw status code if it is unknown.
            pub fn status(&self) -> Result<Status, u8> {
                self.status.try_into()
            }

            /// Returns the reported remaining scene table capacity across all groups.
            /// A value of 0xfe means at least one entry is available. A value of 0xff means
            /// the capacity is unknown.
            #[must_use]
            pub const fn capacity(&self) -> u8 {
                self.capacity
            }

            /// Returns the reported group ID.
            #[must_use]
            pub const fn group_id(&self) -> Uint16 {
                self.group_id
            }

            /// Returns the reported scene IDs on success, including an empty list if applicable.
            #[must_use]
            pub fn scene_list(&self) -> Option<&[Uint8]> {
                self.scene_list.as_ref().map(SceneList::as_slice)
            }
        }

        from_le_stream {
            fn from_le_stream<I>(mut bytes: I) -> Option<Self>
            where
                I: Iterator<Item = u8>,
            {
                let status = u8::from_le_stream(&mut bytes)?;
                let capacity = u8::from_le_stream(&mut bytes)?;
                let group_id = Uint16::from_le_stream(&mut bytes)?;
                let scene_list = if status == u8::from(Status::Success) {
                    Some(SceneList::from_le_stream(&mut bytes)?)
                } else {
                    None
                };
                bytes.next().is_none().then_some(Self { status, capacity, group_id, scene_list })
            }
        }
    }
}

#[cfg(feature = "serde")]
impl TryFrom<MembershipResponseFields> for GetSceneMembershipResponse {
    type Error = &'static str;

    fn try_from(fields: MembershipResponseFields) -> Result<Self, Self::Error> {
        if (fields.status == u8::from(Status::Success)) != fields.scene_list.is_some() {
            return Err("the scene list must be present exactly when the status is success");
        }
        Ok(Self {
            status: fields.status,
            capacity: fields.capacity,
            group_id: fields.group_id,
            scene_list: fields.scene_list,
        })
    }
}
