use le_stream::{FromLeStream, ToLeStream};
#[cfg(not(feature = "serde"))]
use serde_json as _;
use zb_core::types::{Bool, Int16, String, Uint8, Uint16};

use super::{
    AddScene, EnhancedAddScene, EnhancedViewSceneResponse, ExtensionFieldSets,
    ExtensionFieldSetsError, GetSceneMembershipResponse, RecallScene, SceneData, SceneName,
    SceneTable, SceneTableExtension, SceneTransitionFraction, ViewSceneResponse,
};
use crate::Status;

const GROUP: Uint16 = Uint16::new(0x1234);
const SCENE_ID: Uint8 = Uint8::new(7);
const ON: SceneTableExtension = SceneTableExtension::OnOff(Bool::TRUE);
const FOCUS: [SceneTableExtension; 4] = [
    ON,
    SceneTableExtension::CurrentLevel(Uint8::new(180)),
    SceneTableExtension::CurrentX(Uint16::new(0x616b)),
    SceneTableExtension::CurrentY(Uint16::new(0x607d)),
];
const FOCUS_FIELDS: [u8; 15] = [
    0x06, 0x00, 0x01, 0x01, 0x08, 0x00, 0x01, 0xb4, 0x00, 0x03, 0x04, 0x6b, 0x61, 0x7d, 0x60,
];
const TEMPERATURE: SceneTableExtension =
    SceneTableExtension::ColorTemperatureMireds(Uint16::new(250));
const COLOR_FIELDS: [SceneTableExtension; 8] = [
    SceneTableExtension::CurrentX(Uint16::new(0x616b)),
    SceneTableExtension::CurrentY(Uint16::new(0x607d)),
    SceneTableExtension::EnhancedCurrentHue(Uint16::new(u16::MAX)),
    SceneTableExtension::CurrentSaturation(Uint8::new(0x40)),
    SceneTableExtension::ColorLoopActive(Uint8::MIN),
    SceneTableExtension::ColorLoopDirection(Uint8::new(1)),
    SceneTableExtension::ColorLoopTime(Uint16::new(u16::MAX)),
    TEMPERATURE,
];
const COLOR_FIELD_SET: [u8; 16] = [
    0x00, 0x03, 0x0d, 0x6b, 0x61, 0x7d, 0x60, 0xff, 0xff, 0x40, 0x00, 0x01, 0xff, 0xff, 0xfa, 0x00,
];
const ON_OFF_FIELD_SET: [u8; 4] = [0x06, 0x00, 0x01, 0x01];

#[test]
fn focus_scene_has_one_wire_field_set_per_cluster() {
    let fields = ExtensionFieldSets::try_from_iter(FOCUS).expect("four extension attributes fit");
    let name = String::try_from("Focus").expect("short scene name");
    let scene = SceneData::new(Uint16::new(2), name.clone(), fields.clone());
    let add = AddScene::new(GROUP, SCENE_ID, scene.clone());
    let add_bytes = [
        0x34, 0x12, 0x07, 0x02, 0x00, 0x05, b'F', b'o', b'c', b'u', b's',
    ]
    .into_iter()
    .chain(FOCUS_FIELDS);
    assert!(add.clone().to_le_stream().eq(add_bytes.clone()));
    assert_eq!(AddScene::from_le_stream(add_bytes), Some(add));

    let view_bytes = [0x00, 0x34, 0x12, 0x07, 0x02, 0x00, 0xff]
        .into_iter()
        .chain(FOCUS_FIELDS);
    let view =
        ViewSceneResponse::from_le_stream(view_bytes).expect("successful view without a name");
    let stored = view.scene().expect("scene data");
    assert!(stored.scene_name().is_non_value());
    assert_eq!(stored.transition_time(), scene.transition_time());
    assert_eq!(stored.extension_field_sets(), FOCUS);

    let enhanced = SceneData::new(Uint16::new(25), name, fields);
    let add = EnhancedAddScene::new(GROUP, SCENE_ID, enhanced.clone());
    let add_bytes = [
        0x34, 0x12, 0x07, 0x19, 0x00, 0x05, b'F', b'o', b'c', b'u', b's',
    ]
    .into_iter()
    .chain(FOCUS_FIELDS);
    assert!(add.clone().to_le_stream().eq(add_bytes.clone()));
    assert_eq!(
        EnhancedAddScene::from_le_stream(add_bytes.clone()),
        Some(add)
    );

    let view_bytes = core::iter::once(0x00).chain(add_bytes);
    let view = EnhancedViewSceneResponse::from_le_stream(view_bytes.clone())
        .expect("successful enhanced view");
    assert_eq!(view.scene(), Some(&enhanced));
    assert!(view.to_le_stream().eq(view_bytes));
}

#[test]
#[expect(
    clippy::default_trait_access,
    reason = "the unqualified default checks that legacy callers still get type inference"
)]
fn short_scene_constructors_accept_const_and_inferred_inputs() {
    const fn short_scene(name: String<16>, fields: ExtensionFieldSets) -> SceneData {
        SceneData::new(Uint16::new(0), name, fields)
    }
    const fn short_table(
        name: String<16>,
        fields: ExtensionFieldSets,
        fraction: SceneTransitionFraction,
    ) -> SceneTable {
        SceneTable::new(GROUP, SCENE_ID, name, Uint16::new(0), fields, fraction)
    }

    let fields = ExtensionFieldSets::try_from_iter([]).unwrap();
    let scene = short_scene(String::default(), fields.clone());
    let inferred = SceneData::new(Uint16::new(0), Default::default(), fields.clone());
    let full = SceneData::new_with_name(
        Uint16::new(0),
        SceneName::from_encoded(String::default()),
        fields.clone(),
    );
    assert_eq!(scene, inferred);
    assert_eq!(scene, full);
    assert!(scene.scene_name().is_empty());
    #[cfg(feature = "serde")]
    assert_eq!(
        serde_json::to_string(&scene).unwrap(),
        serde_json::to_string(&full).unwrap()
    );
    let table = short_table(
        String::default(),
        fields,
        SceneTransitionFraction::default(),
    );
    assert_eq!(table.scene_name(), Ok(""));
}

#[test]
fn scene_names_round_trip_multibyte_characters() {
    use crate::Frame;

    let text = "é".repeat(16);
    let name = SceneName::try_from(text.as_str()).unwrap();
    assert_eq!(name.len(), 32);
    assert!(SceneName::try_from("é".repeat(17).as_str()).is_err());
    let bytes = [0x34, 0x12, 7, 2, 0, 32].into_iter().chain(text.bytes());
    let frame = Frame::parse(0x0005, [0x01, 0x42, 0x00].into_iter().chain(bytes.clone())).unwrap();
    let command = AddScene::try_from(frame.into_payload()).unwrap();
    assert_eq!(command.scene().scene_name(), &name);
    assert!(command.to_le_stream().eq(bytes));

    let table_wire = [0x34, 0x12, 7, 32]
        .into_iter()
        .chain(text.bytes())
        .chain([2, 0, 0]);
    let table = SceneTable::from_le_stream(table_wire.clone()).unwrap();
    assert_eq!(table.scene_name(), Ok(text.as_str()));
    assert!(table.to_le_stream().eq(table_wire));
}

#[test]
fn scene_table_round_trips_a_name_in_the_peers_encoding() {
    const PREFIX: [u8; 7] = [0x34, 0x12, 7, 1, 0xe9, 2, 0];
    const TRANSITION_FRACTION: u8 = 8;
    let wire = PREFIX
        .into_iter()
        .chain(FOCUS_FIELDS)
        .chain([TRANSITION_FRACTION]);
    let latin1 = |bytes: &[u8]| Some(bytes.len());
    let table = SceneTable::from_le_stream_with_name_decoder(wire.clone(), &latin1).unwrap();
    assert_eq!(table.scene_name_raw(), Some([0xe9].as_slice()));
    assert_eq!(table.extension_field_sets(), FOCUS);
    assert!(table.to_le_stream().eq(wire.clone()));
    assert!(SceneTable::from_le_stream(wire.clone()).is_none());
    assert!(
        SceneTable::from_le_stream_with_name_decoder(wire.clone(), &|_: &[u8]| Some(17)).is_none()
    );
    assert!(SceneTable::from_le_stream_with_name_decoder(wire, &|_: &[u8]| None).is_none());
}

#[test]
fn default_scene_parser_rejects_oversized_utf8_names() {
    use crate::Frame;

    const NAME: &[u8] = b"abcdefghijklmnopq";
    let wire = [0x01, 0x42, 0x00, 0x34, 0x12, 7, 2, 0, 17]
        .into_iter()
        .chain(NAME.iter().copied());
    assert!(AddScene::from_le_stream(wire.clone().skip(3)).is_none());
    assert!(EnhancedAddScene::from_le_stream(wire.clone().skip(3)).is_none());
    assert!(Frame::parse(0x0005, wire.clone()).is_err());
    let frame = Frame::parse_with_encoded_names(0x0005, wire).unwrap();
    let scene = AddScene::try_from(frame.into_payload()).unwrap();
    assert_eq!(scene.scene().scene_name().as_bytes(), Some(NAME));
}

#[cfg(feature = "serde")]
#[test]
fn scene_name_serde_validates_standalone_utf8() {
    for invalid in [
        serde_json::json!([233]),
        serde_json::json!(b"abcdefghijklmnopq"),
    ] {
        assert!(serde_json::from_value::<SceneName>(invalid).is_err());
    }
    let name = SceneName::try_from("é".repeat(16).as_str()).unwrap();
    let json = serde_json::to_string(&name).unwrap();
    assert_eq!(serde_json::from_str::<SceneName>(&json).unwrap(), name);
}

#[cfg(feature = "serde")]
#[test]
fn scene_command_and_table_serde_round_trip_peer_encoded_names() {
    use crate::Frame;

    const SCENES_CLUSTER: u16 = 0x0005;
    const ADD_SCENE: [u8; 10] = [0x01, 0x42, 0x00, 0x34, 0x12, 7, 2, 0, 1, 0xe9];
    let latin1 = |bytes: &[u8]| Some(bytes.len());
    let frame =
        Frame::parse_with_name_decoder(SCENES_CLUSTER, ADD_SCENE.into_iter(), &latin1).unwrap();
    let scene = AddScene::try_from(frame.into_payload()).unwrap();
    let json = serde_json::json!({
        "group_id": 4660,
        "scene_id": 7,
        "scene": {
            "transition_time": 2,
            "scene_name": [233],
            "extension_field_sets": []
        }
    });
    assert_eq!(serde_json::to_value(&scene).unwrap(), json);
    assert_eq!(serde_json::from_value::<AddScene>(json).unwrap(), scene);

    let data = scene.scene();
    let table = SceneTable::new_with_name(
        GROUP,
        SCENE_ID,
        data.scene_name().clone(),
        data.transition_time(),
        ExtensionFieldSets::default(),
        SceneTransitionFraction::default(),
    );
    let json = serde_json::to_value(&table).unwrap();
    assert_eq!(json["scene_name"], serde_json::json!([233]));
    assert_eq!(serde_json::from_value::<SceneTable>(json).unwrap(), table);
}

#[test]
fn rejects_gaps_before_supplied_scene_fields() {
    for (field, cluster_id) in [
        (TEMPERATURE, 0x0300),
        (
            SceneTableExtension::CurrentPositionTiltPercentage(Uint8::new(50)),
            0x0102,
        ),
        (
            SceneTableExtension::OccupiedHeatingSetpoint(Int16::new(2000)),
            0x0201,
        ),
    ] {
        assert_eq!(
            ExtensionFieldSets::try_from_iter([field]),
            Err(ExtensionFieldSetsError::MissingField {
                cluster_id,
                index: 0
            }),
        );
    }

    let fields = [
        COLOR_FIELDS[0],
        SceneTableExtension::EnhancedCurrentHue(Uint16::new(0x1234)),
    ];
    let fields = fields.into_iter().collect::<crate::storage::Extensions>();
    assert_eq!(
        ExtensionFieldSets::try_from(fields),
        Err(ExtensionFieldSetsError::MissingField {
            cluster_id: 0x0300,
            index: 1
        }),
    );
}

#[test]
fn color_readback_preserves_full_range_values_and_temperature() {
    let wire = [0x00, 0x34, 0x12, 0x07, 0x02, 0x00, 0x00]
        .into_iter()
        .chain(COLOR_FIELD_SET);
    let view = ViewSceneResponse::from_le_stream(wire.clone());

    let view = view.expect("full Color Control field set");
    assert_eq!(
        view.scene().expect("scene data").extension_field_sets(),
        COLOR_FIELDS
    );
    assert!(view.to_le_stream().eq(wire));

    let fields =
        ExtensionFieldSets::try_from_iter(COLOR_FIELDS).expect("full Color Control prefix");
    assert!(fields.to_le_stream().eq(COLOR_FIELD_SET));
}

#[test]
fn view_scene_repairs_only_the_known_color_control_truncation() {
    const VIEW_HEADER: [u8; 7] = [0x00, 0x34, 0x12, 0x07, 0x02, 0x00, 0x00];
    const SHORT_FIELD_SET_SIZE: usize = 12;
    const SHORT_FIELD_SET_LENGTH: u8 = 9;
    const REPAIRED_TEMPERATURE: SceneTableExtension =
        SceneTableExtension::ColorTemperatureMireds(Uint16::MIN);

    let short = &COLOR_FIELD_SET[..SHORT_FIELD_SET_SIZE];
    let malformed = VIEW_HEADER.into_iter().chain(short.iter().copied());
    let decoded = ViewSceneResponse::from_le_stream(malformed.clone());
    if cfg!(feature = "relaxed-view-scene") {
        let repaired = decoded.expect("known terminal Color Control truncation");
        let mut expected_fields = COLOR_FIELDS;
        expected_fields[COLOR_FIELDS.len() - 1] = REPAIRED_TEMPERATURE;
        assert_eq!(
            repaired.scene().unwrap().extension_field_sets(),
            expected_fields
        );
        let fields = ExtensionFieldSets::try_from_iter(expected_fields).unwrap();
        assert!(
            repaired
                .to_le_stream()
                .eq(VIEW_HEADER.into_iter().chain(fields.to_le_stream()))
        );
    } else {
        assert!(decoded.is_none());
    }

    assert!(EnhancedViewSceneResponse::from_le_stream(malformed.clone()).is_none());
    assert!(AddScene::from_le_stream(malformed.skip(1)).is_none());
    assert!(ExtensionFieldSets::from_le_stream(short.iter().copied()).is_none());

    let mut correct_short = [0; SHORT_FIELD_SET_SIZE];
    correct_short.copy_from_slice(short);
    correct_short[2] = SHORT_FIELD_SET_LENGTH;
    let valid = ViewSceneResponse::from_le_stream(VIEW_HEADER.into_iter().chain(correct_short))
        .expect("valid nine-byte field set");
    assert_eq!(
        valid.scene().unwrap().extension_field_sets(),
        &COLOR_FIELDS[..COLOR_FIELDS.len() - 2],
    );

    for length in [
        SHORT_FIELD_SET_SIZE - 1,
        SHORT_FIELD_SET_SIZE + 1,
        COLOR_FIELD_SET.len() - 1,
    ] {
        let wire = VIEW_HEADER
            .into_iter()
            .chain(COLOR_FIELD_SET[..length].iter().copied());
        assert!(ViewSceneResponse::from_le_stream(wire).is_none());
    }
    let other_cluster = [0x06, 0x00].into_iter().chain(short[2..].iter().copied());
    assert!(
        ViewSceneResponse::from_le_stream(VIEW_HEADER.into_iter().chain(other_cluster)).is_none()
    );
    let duplicate = VIEW_HEADER
        .into_iter()
        .chain(correct_short)
        .chain(short.iter().copied());
    assert!(ViewSceneResponse::from_le_stream(duplicate).is_none());
}

#[test]
fn color_coordinates_share_one_field_set_in_zcl_order() {
    let x = SceneTableExtension::CurrentX(Uint16::new(0x1234));
    let y = SceneTableExtension::CurrentY(Uint16::new(0x5678));
    let wire = [0x00, 0x03, 0x04, 0x34, 0x12, 0x78, 0x56];
    let decoded = ExtensionFieldSets::from_le_stream(wire.into_iter());

    let fields = ExtensionFieldSets::try_from_iter([y, x]).expect("two color attributes fit");
    assert!(fields.to_le_stream().eq(wire));
    assert_eq!(decoded.expect("valid color fields").as_slice(), [x, y]);
}

#[test]
fn scene_table_reads_transition_fraction_after_extensions() {
    let wire = [0x34, 0x12, 0x07, 0x00, 0x02, 0x00]
        .into_iter()
        .chain(ON_OFF_FIELD_SET)
        .chain([5]);
    let entry = SceneTable::from_le_stream(wire.clone()).expect("scene table entry");
    assert_eq!(entry.extension_field_sets(), [ON]);
    assert_eq!(
        entry.transition_time100ms(),
        Some(core::time::Duration::from_millis(500)),
    );
    assert!(entry.to_le_stream().eq(wire));
}

#[test]
fn extensions_skip_unknown_clusters_and_future_fields() {
    let bytes = [
        0x00, 0xff, 0x02, 0xaa, 0xbb, // Unknown cluster.
        0x06, 0x00, 0x02, 0x01, 0xcc, // On/Off and a future trailing attribute.
    ];
    let fields = ExtensionFieldSets::from_le_stream(bytes.into_iter()).expect("valid field sets");
    assert_eq!(fields.as_slice(), [SceneTableExtension::OnOff(Bool::TRUE)]);
}

#[test]
fn malformed_extension_lengths_cannot_cross_cluster_boundaries() {
    for bytes in [
        &[0x06, 0x00][..],
        &[0x06, 0x00, 0x02, 0x01],
        &[0x00, 0xff, 0x02, 0x01],
        &[0x00, 0x03, 0x01, 0xff, 0x06, 0x00, 0x01, 0x01],
        &COLOR_FIELD_SET[..COLOR_FIELD_SET.len() - 1],
        &[0x06, 0x00, 0x01, 0x01, 0x06, 0x00, 0x01, 0x00],
    ] {
        assert!(ExtensionFieldSets::from_le_stream(bytes.iter().copied()).is_none());
    }
}

#[test]
fn view_failures_omit_scene_data() {
    let bytes = [0x8b, 0x34, 0x12, 0x07];
    let view = ViewSceneResponse::from_le_stream(bytes.into_iter()).expect("short failure");
    assert_eq!(view.status(), Ok(Status::NotFound));
    assert_eq!(view.group_id(), GROUP);
    assert_eq!(view.scene_id(), SCENE_ID);
    assert_eq!(view.scene(), None);
    assert!(view.to_le_stream().eq(bytes));

    let view = EnhancedViewSceneResponse::from_le_stream(bytes.into_iter())
        .expect("short enhanced failure");
    assert_eq!(view.status(), Ok(Status::NotFound));
    assert_eq!(view.scene(), None);
    assert!(view.to_le_stream().eq(bytes));

    assert!(ViewSceneResponse::from_le_stream([0x00, 0x34, 0x12, 0x07].into_iter()).is_none());
    assert!(
        EnhancedViewSceneResponse::from_le_stream([0x00, 0x34, 0x12, 0x07].into_iter()).is_none()
    );
}

#[test]
fn membership_reports_capacity_and_only_includes_scene_ids_on_success() {
    let bytes = [0x85, 0xff, 0x34, 0x12];
    let reply =
        GetSceneMembershipResponse::from_le_stream(bytes.into_iter()).expect("short failure");
    assert_eq!(reply.status(), Ok(Status::InvalidField));
    assert_eq!(reply.capacity(), 0xff);
    assert_eq!(reply.group_id(), GROUP);
    assert_eq!(reply.scene_list(), None);
    assert!(reply.to_le_stream().eq(bytes));

    let bytes = [0x00, 0xfe, 0x34, 0x12, 0x02, 0x07, 0x08];
    let reply = GetSceneMembershipResponse::from_le_stream(bytes.into_iter()).expect("success");
    assert_eq!(reply.capacity(), 0xfe);
    assert_eq!(
        reply.scene_list(),
        Some([SCENE_ID, Uint8::new(8)].as_slice())
    );
    assert!(reply.to_le_stream().eq(bytes));

    for bytes in [
        &[0x00, 0xff, 0x34, 0x12][..],
        &[0x00, 0xff, 0x34, 0x12, 0x02, 0x07],
        &[0x00, 0xff, 0x34, 0x12, 0x00, 0x07],
    ] {
        assert!(GetSceneMembershipResponse::from_le_stream(bytes.iter().copied()).is_none());
    }
}

#[test]
fn recall_supports_omitted_transition_and_decisecond_override() {
    let stored_bytes = [0x34, 0x12, 0x07];
    let stored = RecallScene::from_le_stream(stored_bytes.into_iter()).expect("stored transition");
    assert_eq!(stored.transition_time(), None);
    assert!(stored.to_le_stream().eq(stored_bytes));

    let override_bytes = [0x34, 0x12, 0x07, 0x19, 0x00];
    let overridden = RecallScene::new(GROUP, SCENE_ID, Some(Uint16::new(25)));
    assert!(overridden.clone().to_le_stream().eq(override_bytes));
    assert_eq!(
        RecallScene::from_le_stream(override_bytes.into_iter()),
        Some(overridden)
    );
    assert_eq!(
        RecallScene::from_le_stream([0x34, 0x12, 0x07, 0xff, 0xff].into_iter())
            .expect("explicit stored transition sentinel")
            .transition_time(),
        Some(Uint16::NONE),
    );
    assert!(RecallScene::from_le_stream([0x34, 0x12, 0x07, 0x19].into_iter()).is_none());
    assert!(
        RecallScene::from_le_stream([0x34, 0x12, 0x07, 0x19, 0x00, 0x00].into_iter()).is_none()
    );
}

#[cfg(feature = "serde")]
mod serde_tests {
    use core::fmt::Debug;

    use serde::Serialize;
    use serde::de::DeserializeOwned;

    use super::{
        EnhancedViewSceneResponse, ExtensionFieldSets, GROUP, GetSceneMembershipResponse, SCENE_ID,
        SceneData, Status, String, Uint16, ViewSceneResponse,
    };
    use crate::scenes::SceneList;

    const CAPACITY: u8 = 3;
    const TRANSITION_TIME: Uint16 = Uint16::new(2);
    const UNKNOWN_STATUS: u8 = 0x7f;

    #[test]
    fn serde_view_scene_reply_validates_status_and_scene_data() {
        let success = ViewSceneResponse::new(GROUP, SCENE_ID, scene());
        let failure = ViewSceneResponse::failure(Status::NotFound.into(), GROUP, SCENE_ID)
            .expect("a non-success status");

        assert_response_payload(&success, &failure, "scene");
    }

    #[test]
    fn serde_enhanced_view_scene_reply_validates_status_and_scene_data() {
        let success = EnhancedViewSceneResponse::new(GROUP, SCENE_ID, scene());
        let failure = EnhancedViewSceneResponse::failure(UNKNOWN_STATUS, GROUP, SCENE_ID)
            .expect("a non-success status");

        assert_response_payload(&success, &failure, "scene");
    }

    #[test]
    fn serde_membership_reply_accepts_an_empty_list_on_success() {
        let success = GetSceneMembershipResponse::new(CAPACITY, GROUP, SceneList::new());
        let failure =
            GetSceneMembershipResponse::failure(Status::InvalidField.into(), CAPACITY, GROUP)
                .expect("a non-success status");

        assert_response_payload(&success, &failure, "scene_list");
    }

    fn scene() -> SceneData {
        SceneData::new(
            TRANSITION_TIME,
            String::default(),
            ExtensionFieldSets::default(),
        )
    }

    fn assert_response_payload<T>(success: &T, failure: &T, payload_field: &str)
    where
        T: Debug + DeserializeOwned + PartialEq + Serialize,
    {
        let mut success_json = serde_json::to_value(success).expect("serialize successful reply");
        let mut failure_json = serde_json::to_value(failure).expect("serialize failed reply");
        assert_eq!(
            &serde_json::from_value::<T>(success_json.clone()).expect("read valid success"),
            success,
        );
        assert_eq!(
            &serde_json::from_value::<T>(failure_json.clone()).expect("read valid failure"),
            failure,
        );

        let payload = success_json[payload_field].take();
        assert!(!payload.is_null(), "success includes the payload");
        assert!(
            serde_json::from_value::<T>(success_json.clone()).is_err(),
            "success rejects a null payload",
        );
        success_json
            .as_object_mut()
            .expect("reply object")
            .remove(payload_field);
        assert!(
            serde_json::from_value::<T>(success_json).is_err(),
            "success rejects an absent payload",
        );

        failure_json[payload_field] = payload;
        assert!(
            serde_json::from_value::<T>(failure_json).is_err(),
            "failure rejects a payload",
        );
    }
}

#[test]
fn thermostat_scene_setpoints_are_signed() {
    const WIRE: [u8; 7] = [0x01, 0x02, 4, 0x34, 0x08, 0x0c, 0xfe];
    let fields = ExtensionFieldSets::from_le_stream(WIRE.into_iter()).unwrap();
    assert_eq!(
        fields.as_slice(),
        [
            SceneTableExtension::OccupiedCoolingSetpoint(Int16::new(2100)),
            SceneTableExtension::OccupiedHeatingSetpoint(Int16::new(-500)),
        ]
    );
    assert!(fields.to_le_stream().eq(WIRE));
}

#[test]
fn scene_transition_fraction_rejects_values_above_nine() {
    const PREFIX: [u8; 6] = [0x34, 0x12, 0x07, 0x00, 0x02, 0x00];
    let valid = SceneTable::from_le_stream(PREFIX.into_iter().chain([9])).unwrap();
    assert_eq!(
        valid.transition_time100ms(),
        Some(core::time::Duration::from_millis(900))
    );
    assert!(valid.to_le_stream().eq(PREFIX.into_iter().chain([9])));
    assert!(SceneTable::from_le_stream(PREFIX.into_iter().chain([10])).is_none());
    assert!(SceneTransitionFraction::try_from(10).is_err());
    assert!(SceneTransitionFraction::try_from(u8::MAX).is_err());
    #[cfg(feature = "serde")]
    assert!(serde_json::from_str::<SceneTransitionFraction>("10").is_err());
}
