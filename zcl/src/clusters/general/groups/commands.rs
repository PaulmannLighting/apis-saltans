use zb_core::Cluster;

pub use self::add_group::AddGroup;
pub use self::add_group_if_identifying::AddGroupIfIdentifying;
pub use self::add_group_response::AddGroupResponse;
pub use self::get_group_membership::GetGroupMembership;
pub use self::get_group_membership_response::GetGroupMembershipResponse;
pub use self::remove_all_groups::RemoveAllGroups;
pub use self::remove_group::RemoveGroup;
pub use self::remove_group_response::RemoveGroupResponse;
pub use self::view_group::ViewGroup;
pub use self::view_group_response::ViewGroupResponse;
use crate::macros::zcl_command_enum;

mod add_group;
mod add_group_if_identifying;
mod add_group_response;
mod get_group_membership;
mod get_group_membership_response;
mod remove_all_groups;
mod remove_group;
mod remove_group_response;
mod view_group;
mod view_group_response;

// Available Groups cluster commands.
zcl_command_enum! {
    { Cluster::Groups } => Groups;
    AddGroup(AddGroup, read_with_names),
    ViewGroup(ViewGroup),
    GetGroupMembership(GetGroupMembership),
    RemoveGroup(RemoveGroup),
    RemoveAllGroups(RemoveAllGroups),
    AddGroupIfIdentifying(AddGroupIfIdentifying, read_with_names),
    AddGroupResponse(AddGroupResponse),
    ViewGroupResponse(ViewGroupResponse, read_with_names),
    GetGroupMembershipResponse(GetGroupMembershipResponse),
    RemoveGroupResponse(RemoveGroupResponse),
}

#[cfg(test)]
mod tests {
    use le_stream::{FromLeStream, ToLeStream};
    use zb_core::types::Uint16;

    use super::{AddGroup, AddGroupIfIdentifying, ViewGroupResponse};
    use crate::Status;
    use crate::groups::{GroupName, InvalidGroupName};

    #[test]
    fn checked_group_constructors_accept_legacy_zcl_strings() {
        use zb_core::GroupId;
        use zb_core::types::String;

        let id = GroupId::try_from(0x1234).unwrap();
        let raw_id = Uint16::new(id.as_u16());
        let name = String::<16>::try_from("Room").unwrap();
        let command = AddGroup::try_new(id, name.clone()).unwrap();
        assert!(
            command
                .to_le_stream()
                .eq([0x34, 0x12, 4, b'R', b'o', b'o', b'm'])
        );
        assert!(AddGroupIfIdentifying::try_new(raw_id, name.clone()).is_ok());
        assert!(ViewGroupResponse::try_new(Status::Success, raw_id, name).is_ok());
        assert_eq!(
            AddGroup::try_new(id, String::<16>::NON_VALUE),
            Err(InvalidGroupName::NonValue)
        );
    }

    #[test]
    fn group_name_fits_legacy_storage_when_its_octets_allow_it() {
        use zb_core::types::String;

        let name = GroupName::try_from("Room").unwrap();
        assert_eq!(
            String::<64>::try_from(name).unwrap().try_as_str(),
            Ok("Room")
        );
        let encoded = String::try_from("a".repeat(65).as_str()).unwrap();
        let name = GroupName::from_encoded(encoded).unwrap();
        assert_eq!(String::<64>::try_from(name.clone()), Err(name));
    }

    #[test]
    fn group_frame_preserves_names_in_the_peers_declared_encoding() {
        use crate::{Cluster, Frame};

        const WIRE: [u8; 7] = [0x01, 0x42, 0x00, 0x34, 0x12, 1, 0xe9];
        assert!(Frame::<Cluster>::parse(0x0004, WIRE.into_iter()).is_err());
        let latin1 = |bytes: &[u8]| Some(bytes.len());
        let frame =
            Frame::<Cluster>::parse_with_name_decoder(0x0004, WIRE.into_iter(), &latin1).unwrap();
        assert_eq!(
            Frame::parse_with_encoded_names(0x0004, WIRE.into_iter()).unwrap(),
            frame
        );
        let command = AddGroup::try_from(frame.into_payload()).unwrap();
        assert_eq!(command.group_name_raw(), [0xe9]);
        assert!(command.group_name().is_err());
        assert!(command.to_le_stream().eq(WIRE[3..].iter().copied()));
        assert!(AddGroup::from_le_stream([0x34, 0x12, 0xff].into_iter()).is_none());
    }

    #[test]
    fn view_group_frames_reject_bytes_after_the_name() {
        use crate::Frame;

        const GROUPS: u16 = 0x0004;
        const HEADER: [u8; 3] = [0x09, 0x42, 0x01];
        const FAILED: [u8; 4] = [0x8b, 0x34, 0x12, 0];
        const SUCCEEDED: [u8; 5] = [0, 0x34, 0x12, 1, 0xe9];
        const TRAILING: u8 = 0xaa;

        let failed = HEADER.into_iter().chain(FAILED);
        assert!(Frame::parse(GROUPS, failed.clone()).is_ok());
        assert!(Frame::parse(GROUPS, failed.chain([TRAILING])).is_err());

        let latin1 = |octets: &[u8]| Some(octets.len());
        let succeeded = HEADER.into_iter().chain(SUCCEEDED);
        assert!(Frame::parse_with_name_decoder(GROUPS, succeeded.clone(), &latin1).is_ok());
        let trailing = succeeded.chain([TRAILING]);
        assert!(Frame::parse_with_name_decoder(GROUPS, trailing.clone(), &latin1).is_err());
        assert!(Frame::parse_with_encoded_names(GROUPS, trailing).is_err());

        let mut stream = FAILED.into_iter().chain([TRAILING]);
        assert!(ViewGroupResponse::from_le_stream(&mut stream).is_some());
        assert_eq!(stream.next(), Some(TRAILING));
    }

    #[test]
    fn groups_response_frames_reject_bytes_after_the_payload() {
        use crate::{Frame, ParseFrameError};

        const GROUPS: u16 = 0x0004;
        const RESPONSES: &[(u8, &[u8])] = &[
            (0x00, &[0, 0x34, 0x12]),
            (0x02, &[0, 1, 0x34, 0x12]),
            (0x03, &[0, 0x34, 0x12]),
        ];
        const TRAILING: u8 = 0xaa;

        for &(command_id, payload) in RESPONSES {
            let wire = [0x09, 0x42, command_id]
                .into_iter()
                .chain(payload.iter().copied());
            assert!(Frame::parse(GROUPS, wire.clone()).is_ok());
            assert_eq!(
                Frame::parse(GROUPS, wire.chain([TRAILING])),
                Err(ParseFrameError::InsufficientPayload)
            );
        }
    }

    #[test]
    fn groups_request_frames_reject_bytes_after_the_payload() {
        use crate::Frame;

        const GROUPS: u16 = 0x0004;
        const REQUESTS: &[(u8, &[u8])] = &[
            (0x00, &[0x34, 0x12, 1, b'A']),
            (0x01, &[0x34, 0x12]),
            (0x02, &[1, 0x34, 0x12]),
            (0x03, &[0x34, 0x12]),
            (0x04, &[]),
            (0x05, &[0x34, 0x12, 1, b'A']),
        ];
        const TRAILING: u8 = 0xaa;
        const PEER_ADD_GROUP: [u8; 7] = [0x01, 0x42, 0, 0x34, 0x12, 1, 0xe9];
        for &(command_id, payload) in REQUESTS {
            let wire = [0x01, 0x42, command_id]
                .into_iter()
                .chain(payload.iter().copied());
            assert!(Frame::parse(GROUPS, wire.clone()).is_ok());
            assert!(Frame::parse(GROUPS, wire.chain([TRAILING])).is_err());
        }

        let latin1 = |octets: &[u8]| Some(octets.len());
        assert!(
            Frame::parse_with_name_decoder(GROUPS, PEER_ADD_GROUP.into_iter(), &latin1).is_ok()
        );
        let trailing = PEER_ADD_GROUP.into_iter().chain([TRAILING]);
        assert!(Frame::parse_with_name_decoder(GROUPS, trailing.clone(), &latin1).is_err());
        assert!(Frame::parse_with_encoded_names(GROUPS, trailing).is_err());

        let mut stream = REQUESTS[0].1.iter().copied().chain([TRAILING]);
        assert!(AddGroup::from_le_stream(&mut stream).is_some());
        assert_eq!(stream.next(), Some(TRAILING));
    }

    #[test]
    fn default_group_parser_and_checked_constructor_reject_oversized_utf8_names() {
        use zb_core::GroupId;
        use zb_core::types::String;

        use crate::Frame;

        const NAME: &[u8] = b"abcdefghijklmnopq";
        let name = String::<64>::try_from(core::str::from_utf8(NAME).unwrap()).unwrap();
        let id = GroupId::try_from(0x1234).unwrap();
        assert_eq!(AddGroup::try_new(id, name), Err(InvalidGroupName::TooLong));

        let wire = [0x01, 0x42, 0x00, 0x34, 0x12, 17]
            .into_iter()
            .chain(NAME.iter().copied());
        assert!(AddGroup::from_le_stream(wire.clone().skip(3)).is_none());
        assert!(Frame::parse(0x0004, wire.clone()).is_err());
        assert!(
            Frame::parse_with_name_decoder(0x0004, wire.clone(), &|bytes: &[u8]| Some(bytes.len()))
                .is_err()
        );
        assert!(Frame::parse_with_encoded_names(0x0004, wire).is_ok());
    }

    #[cfg(feature = "serde")]
    #[test]
    fn group_serde_validates_default_names_and_can_import_encoded_octets() {
        #[derive(serde::Deserialize)]
        struct Stored {
            #[serde(deserialize_with = "GroupName::deserialize_encoded")]
            name: GroupName,
        }

        let valid = GroupName::try_from("é".repeat(16).as_str()).unwrap();
        let json = serde_json::to_value(&valid).unwrap();
        assert_eq!(serde_json::from_value::<GroupName>(json).unwrap(), valid);
        for invalid in [
            serde_json::json!([233]),
            serde_json::json!(b"abcdefghijklmnopq"),
        ] {
            assert!(serde_json::from_value::<GroupName>(invalid).is_err());
        }

        let stored = serde_json::from_str::<Stored>(r#"{"name":[233]}"#).unwrap();
        assert_eq!(stored.name.as_bytes(), [233]);
    }

    #[cfg(feature = "serde")]
    #[test]
    fn group_command_serde_round_trips_peer_encoded_names() {
        use crate::Frame;

        const GROUP_CLUSTER: u16 = 0x0004;
        const ADD_GROUP: [u8; 7] = [0x01, 0x42, 0x00, 0x34, 0x12, 1, 0xe9];
        const ADD_IF_IDENTIFYING: [u8; 7] = [0x01, 0x42, 0x05, 0x34, 0x12, 1, 0xe9];
        const VIEW_RESPONSE: [u8; 8] = [0x09, 0x42, 0x01, 0, 0x34, 0x12, 1, 0xe9];
        let latin1 = |bytes: &[u8]| Some(bytes.len());
        let parse = |wire: &[u8]| {
            Frame::parse_with_name_decoder(GROUP_CLUSTER, wire.iter().copied(), &latin1)
                .unwrap()
                .into_payload()
        };

        let add = AddGroup::try_from(parse(&ADD_GROUP)).unwrap();
        let add_if = AddGroupIfIdentifying::try_from(parse(&ADD_IF_IDENTIFYING)).unwrap();
        let view = ViewGroupResponse::try_from(parse(&VIEW_RESPONSE)).unwrap();
        let request = serde_json::json!({"group_id": 4660, "group_name": [233]});
        let response = serde_json::json!({"status": 0, "group_id": 4660, "group_name": [233]});
        assert_eq!(serde_json::to_value(&add).unwrap(), request);
        assert_eq!(serde_json::to_value(&add_if).unwrap(), request);
        assert_eq!(serde_json::to_value(&view).unwrap(), response);
        assert_eq!(
            serde_json::from_value::<AddGroup>(request.clone()).unwrap(),
            add
        );
        assert_eq!(
            serde_json::from_value::<AddGroupIfIdentifying>(request).unwrap(),
            add_if
        );
        assert_eq!(
            serde_json::from_value::<ViewGroupResponse>(response).unwrap(),
            view
        );
    }

    #[cfg(feature = "serde")]
    #[test]
    fn failed_view_group_response_requires_an_empty_name_in_serde() {
        const GROUP_ID: u16 = 0x1234;
        const UNKNOWN_STATUS: u8 = 0xf0;
        for status in [Status::NotFound as u8, UNKNOWN_STATUS] {
            for name in [serde_json::json!([233]), serde_json::json!(b"Room")] {
                let json =
                    serde_json::json!({"status": status, "group_id": GROUP_ID, "group_name": name});
                assert!(serde_json::from_value::<ViewGroupResponse>(json).is_err());
            }
            let empty =
                serde_json::json!({"status": status, "group_id": GROUP_ID, "group_name": []});
            let response = serde_json::from_value::<ViewGroupResponse>(empty.clone()).unwrap();
            assert_eq!(serde_json::to_value(&response).unwrap(), empty);
            assert!(response.to_le_stream().eq([status, 0x34, 0x12, 0]));
        }
    }

    #[test]
    fn group_names_use_a_character_limit_and_failures_have_empty_names() {
        let unicode = "é".repeat(16);
        assert_eq!(
            GroupName::try_from(unicode.as_str())
                .unwrap()
                .as_bytes()
                .len(),
            32
        );
        assert_eq!(
            GroupName::try_from("abcdefghijklmnopq"),
            Err(InvalidGroupName::TooLong)
        );
        let oversized = [0x34, 0x12, 17].into_iter().chain(*b"abcdefghijklmnopq");
        assert!(AddGroupIfIdentifying::from_le_stream(oversized).is_none());

        let failure = ViewGroupResponse::new(
            Status::NotFound,
            Uint16::new(0x1234),
            GroupName::try_from("Room").unwrap(),
        );
        assert!(failure.to_le_stream().eq([0x8b, 0x34, 0x12, 0]));
        assert!(
            ViewGroupResponse::from_le_stream([0x8b, 0x34, 0x12, 1, b'X'].into_iter()).is_none()
        );
        assert!(ViewGroupResponse::from_le_stream([0x8b, 0x34, 0x12, 0].into_iter()).is_some());
    }
}
