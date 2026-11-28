use core::iter::{Chain, Once, once};

use le_stream::{FromLeStream, ToLeStream};
use zb_core::types::Uint16;
use zb_core::{Cluster, Direction};

use crate::Status;
use crate::frame::NameValidation;
use crate::groups::GroupName;
use crate::macros::zcl_command;

type ResponseBytes =
    Chain<Chain<Once<u8>, <Uint16 as ToLeStream>::Iter>, <GroupName as ToLeStream>::Iter>;

zcl_command! {
    /// Represents a response to an `ViewGroup` command.
    #[cfg_attr(feature = "serde", serde(try_from = "ResponseFields"))]
    ViewGroupResponse {
        { Cluster::Groups } => Groups;
        command_id: 0x01;
        direction: Direction::ServerToClient;
        disable_default_response: true;
        fields {
            status: u8,
            group_id: Uint16,
            group_name: GroupName,
        }

        constructor {
            /// Creates a new `ViewGroupResponse` with the given status and group ID.
            #[must_use]
            pub fn new(status: Status, group_id: Uint16, group_name: GroupName) -> Self {
                Self {
                    status: status.into(),
                    group_id,
                    group_name: if status == Status::Success { group_name } else { GroupName::default() },
                }
            }

            /// Creates a response from a name that needs validation.
            ///
            /// # Errors
            /// Returns an error if the supplied group name is invalid.
            pub fn try_new<T>(status: Status, group_id: Uint16, group_name: T) -> Result<Self, T::Error>
            where
                T: TryInto<GroupName>,
            {
                Ok(Self::new(status, group_id, group_name.try_into()?))
            }
        }

        getters {
            /// Returns the status of the response.
            ///
            /// # Errors
            ///
            /// If the status byte does not correspond to a valid `Status`, this will return the raw status value as an error.
            pub fn status(&self) -> Result<Status, u8> {
                Status::try_from(self.status)
            }

            /// Returns the group ID associated with the response.
            #[must_use]
            pub const fn group_id(&self) -> Uint16 {
                self.group_id
            }

            /// Returns the name of the group associated with the response.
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

        to_le_stream {
            type Iter = ResponseBytes;

            fn to_le_stream(self) -> Self::Iter {
                once(self.status)
                    .chain(self.group_id.to_le_stream())
                    .chain(self.group_name.to_le_stream())
            }
        }
    }
}

#[cfg(feature = "serde")]
#[derive(serde::Deserialize)]
#[serde(rename = "ViewGroupResponse")]
struct ResponseFields {
    status: u8,
    group_id: Uint16,
    #[serde(deserialize_with = "GroupName::deserialize_encoded")]
    group_name: GroupName,
}

#[cfg(feature = "serde")]
impl TryFrom<ResponseFields> for ViewGroupResponse {
    type Error = &'static str;

    fn try_from(fields: ResponseFields) -> Result<Self, Self::Error> {
        Self::try_from_fields(fields.status, fields.group_id, fields.group_name)
            .ok_or("a failed View Group response must have an empty name")
    }
}

impl ViewGroupResponse {
    pub(crate) fn read_frame_with_names<I>(mut bytes: I, names: NameValidation<'_>) -> Option<Self>
    where
        I: Iterator<Item = u8>,
    {
        let response = Self::read_with_names(&mut bytes, names)?;
        bytes.next().is_none().then_some(response)
    }

    fn read_with_names<I>(mut bytes: I, names: NameValidation<'_>) -> Option<Self>
    where
        I: Iterator<Item = u8>,
    {
        let status = u8::from_le_stream(&mut bytes)?;
        let group_id = Uint16::from_le_stream(&mut bytes)?;
        let group_name = GroupName::read_with_names(bytes, names)?;
        Self::try_from_fields(status, group_id, group_name)
    }

    fn try_from_fields(status: u8, group_id: Uint16, group_name: GroupName) -> Option<Self> {
        if status != Status::Success as u8 && !group_name.as_bytes().is_empty() {
            return None;
        }
        Some(Self {
            status,
            group_id,
            group_name,
        })
    }
}
