use core::iter::Chain;

use le_stream::{FromLeStream, ToLeStream};
use zb_core::types::{Uint8, Uint16};
use zb_core::{Cluster, Direction, GroupId};

use crate::clusters::general::groups::types::{Capacity, GroupList};
use crate::macros::zcl_command;

zcl_command! {
    /// Response to a Get Group Membership command.
    GetGroupMembershipResponse {
        { Cluster::Groups } => Groups;
        command_id: 0x02;
        direction: Direction::ServerToClient;
        disable_default_response: true;
        fields {
            capacity: Uint8,
            groups: MembershipGroups,
        }

        constructor {
            /// Create a response containing valid group identifiers.
            ///
            /// # Panics
            /// Panics if the list contains an invalid group ID. Use [`Self::try_new`] for
            /// untrusted input.
            #[must_use]
            pub fn new(capacity: Uint8, groups: GroupList) -> Self {
                Self::try_new(capacity, groups).expect("membership responses require valid group IDs")
            }

            /// Create a response containing valid group identifiers.
            ///
            /// # Errors
            /// Returns the first invalid group ID as its raw 16-bit value.
            pub fn try_new(capacity: Uint8, groups: GroupList) -> Result<Self, u16> {
                Ok(Self {
                    capacity,
                    groups: groups.try_into()?,
                })
            }
        }

        getters {
            /// Return the remaining capacity of the group table.
            #[must_use]
            pub const fn capacity(&self) -> Option<Capacity> {
                Capacity::from_uint8(self.capacity)
            }

            /// Return the groups in the group table.
            #[must_use]
            pub fn groups(&self) -> &[Uint16] {
                &self.groups.0
            }
        }

        to_le_stream {
            type Iter = Chain<<Uint8 as ToLeStream>::Iter, <GroupList as ToLeStream>::Iter>;

            fn to_le_stream(self) -> Self::Iter {
                self.capacity.to_le_stream().chain(self.groups.0.to_le_stream())
            }
        }
    }
}

#[cfg_attr(feature = "serde", derive(serde::Serialize), serde(transparent))]
#[derive(Clone, Debug, Eq, Hash, Ord, PartialEq, PartialOrd)]
struct MembershipGroups(GroupList);

impl TryFrom<GroupList> for MembershipGroups {
    type Error = u16;

    fn try_from(groups: GroupList) -> Result<Self, Self::Error> {
        for group in &groups {
            GroupId::try_from(group.into_inner())?;
        }
        Ok(Self(groups))
    }
}

impl FromLeStream for MembershipGroups {
    fn from_le_stream<I>(mut bytes: I) -> Option<Self>
    where
        I: Iterator<Item = u8>,
    {
        let count = u8::from_le_stream(&mut bytes)?;
        let mut groups = GroupList::new();
        for _ in 0..count {
            groups.push(Uint16::from_le_stream(&mut bytes)?).ok()?;
        }
        groups.try_into().ok()
    }
}

#[cfg(feature = "serde")]
impl<'de> serde::Deserialize<'de> for MembershipGroups {
    fn deserialize<D>(deserializer: D) -> Result<Self, D::Error>
    where
        D: serde::Deserializer<'de>,
    {
        let groups = GroupList::deserialize(deserializer)?;
        Self::try_from(groups).map_err(|id| {
            serde::de::Error::custom(format_args!("invalid membership group ID {id:#06x}"))
        })
    }
}

#[cfg(test)]
mod tests {
    use le_stream::{FromLeStream, ToLeStream};
    use zb_core::types::{Uint8, Uint16};

    use super::GetGroupMembershipResponse;
    use crate::Frame;

    const CLUSTER: u16 = 0x0004;
    const HEADER: [u8; 3] = [0x09, 0x42, 0x02];
    const CAPACITY: u8 = 0xfe;
    const VALID_IDS: [u16; 2] = [0x0001, 0xfff7];
    const INVALID_IDS: [u16; 3] = [0x0000, 0xfff8, 0xffff];
    const PAYLOAD: [u8; 6] = [CAPACITY, 2, 0x01, 0x00, 0xf7, 0xff];

    #[test]
    fn membership_responses_round_trip_valid_groups() {
        let response = GetGroupMembershipResponse::new(
            Uint8::new(CAPACITY),
            VALID_IDS.into_iter().map(Uint16::new).collect(),
        );
        assert!(response.clone().to_le_stream().eq(PAYLOAD));
        assert_eq!(
            GetGroupMembershipResponse::from_le_stream_exact(PAYLOAD.into_iter()).unwrap(),
            response
        );
        assert!(Frame::parse(CLUSTER, HEADER.into_iter().chain(PAYLOAD)).is_ok());
    }

    #[test]
    fn membership_responses_reject_invalid_group_ids() {
        const TWO_GROUPS: u8 = 2;
        for id in INVALID_IDS {
            let groups = [VALID_IDS[0], id].into_iter().map(Uint16::new).collect();
            assert_eq!(
                GetGroupMembershipResponse::try_new(Uint8::new(CAPACITY), groups),
                Err(id)
            );
            let wire = [CAPACITY, TWO_GROUPS]
                .into_iter()
                .chain(VALID_IDS[0].to_le_bytes())
                .chain(id.to_le_bytes());
            assert!(GetGroupMembershipResponse::from_le_stream(wire.clone()).is_none());
            assert!(Frame::parse(CLUSTER, HEADER.into_iter().chain(wire)).is_err());
        }
    }

    #[test]
    fn membership_responses_reject_a_count_that_cannot_fit_the_list() {
        const COUNT: u8 = u8::MAX;
        let wire = [CAPACITY, COUNT]
            .into_iter()
            .chain(core::iter::repeat_n(VALID_IDS[0].to_le_bytes(), usize::from(COUNT)).flatten());
        assert!(Frame::parse(CLUSTER, HEADER.into_iter().chain(wire)).is_err());
    }

    #[cfg(feature = "serde")]
    #[test]
    fn membership_responses_preserve_serde_shape_and_validate_ids() {
        let json = serde_json::json!({"capacity": CAPACITY, "groups": VALID_IDS});
        let response: GetGroupMembershipResponse = serde_json::from_value(json.clone()).unwrap();
        assert!(response.clone().to_le_stream().eq(PAYLOAD));
        assert_eq!(serde_json::to_value(response).unwrap(), json);

        for id in INVALID_IDS {
            let json = serde_json::json!({"capacity": CAPACITY, "groups": [VALID_IDS[0], id]});
            assert!(serde_json::from_value::<GetGroupMembershipResponse>(json).is_err());
        }
    }
}
