//! Reporting configuration commands for the Global cluster.

use num_enum::TryFromPrimitive;
use zb_core::Direction;

pub use self::attribute_status::AttributeStatus;
pub use self::receive::Command as Receive;
pub use self::record::{ConfigurationRecord, EmptyConfiguration};
pub use self::send::Command as Send;
use crate::Status;
use crate::macros::zcl_command;
use crate::storage::Records;

mod attribute_status;
pub mod receive;
mod record;
pub mod send;

const COMMAND_ID: u8 = 0x06;

/// Whether a reporting configuration concerns reports sent or received by the target.
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[derive(Clone, Copy, Debug, Eq, Hash, Ord, PartialEq, PartialOrd, TryFromPrimitive)]
#[repr(u8)]
pub enum ReportingDirection {
    /// Configure how the target sends reports.
    Send = 0x00,

    /// Configure how the target receives reports.
    Receive = 0x01,
}

zcl_command! {
    /// Configure Reporting response containing success or failed attribute configurations.
    #[cfg_attr(feature = "serde", serde(from = "ResponseFields"))]
    Response {
        Global;
        command_id: 0x07;
        direction: Direction::ServerToClient;
        parse_direction: crate::ParseDirection::Both;
        => crate::global::ConfigureReportingResponse;
        fields {
            status: Records<AttributeStatus>,
        }

        constructor {
            /// Creates a response, retaining failures or using a single request-wide success.
            #[must_use]
            pub fn from_statuses(status: Records<AttributeStatus>) -> Self {
                let mut status = status.into_vec();
                status.retain(|record| record.status() != Status::Success as u8);
                if status.is_empty() {
                    status.push(AttributeStatus::success());
                }
                let status = status.into_boxed_slice();
                Self { status }
            }

            /// Validates a list of response records in canonical wire form.
            #[must_use]
            pub fn new(status: Records<AttributeStatus>) -> Option<Self> {
                let first = status.first()?;
                let success = Status::Success as u8;
                if first.status() == success {
                    return (status.len() == 1).then_some(Self { status });
                }
                status.iter().all(|record| record.status() != success).then_some(Self { status })
            }

            /// Validates a list of response records in canonical wire form.
            #[must_use]
            pub fn try_new(status: Records<AttributeStatus>) -> Option<Self> {
                Self::new(status)
            }
        }

        getters {
            /// Returns one request-wide success record or the failed configurations in wire order.
            #[must_use]
            pub fn status(&self) -> &[AttributeStatus] {
                &self.status
            }

            /// Returns whether all attributes were configured successfully.
            #[must_use]
            pub fn is_success(&self) -> bool {
                self.status[0].status() == Status::Success as u8
            }
        }

        from_le_stream {
            fn from_le_stream<I>(bytes: I) -> Option<Self>
            where
                I: Iterator<Item = u8>,
            {
                Self::try_new(Records::from_le_stream(bytes)?)
            }
        }
    }
}

#[cfg(feature = "serde")]
#[derive(serde::Deserialize)]
struct ResponseFields {
    status: Records<AttributeStatus>,
}

#[cfg(feature = "serde")]
impl From<ResponseFields> for Response {
    fn from(fields: ResponseFields) -> Self {
        Self::from_statuses(fields.status)
    }
}

#[cfg(test)]
mod tests {
    use alloc::vec;
    use alloc::vec::Vec;

    use le_stream::{FromLeStream, ToLeStream};
    use zb_core::types::{Bool, Uint16};
    use zb_core::{Direction, TypeId};

    use super::receive::AttributeReportingConfiguration;
    use super::{AttributeStatus, ConfigurationRecord, Receive, Response, Send};
    use crate::clusters::general::{level, on_off};
    use crate::{Analog, Directed, Discrete, Frame, Status};

    const SEND_ATTRIBUTE_ID: u16 = 0x0000;
    const ANALOG_SEND_ATTRIBUTE_ID: u16 = 0x0004;
    const SEND_ATTRIBUTE_DATA_TYPE: u8 = 0x10;
    const RECEIVE_ATTRIBUTE_ID: u16 = 0x1234;
    const MINIMUM_REPORTING_INTERVAL: u16 = 0x0102;
    const MAXIMUM_REPORTING_INTERVAL: u16 = 0x0304;
    const TIMEOUT_PERIOD: u16 = 0x0506;

    #[test]
    fn parses_and_serializes_success_response() {
        let response = Response::from_le_stream([0x00].into_iter()).unwrap();
        assert!(response.is_success());
        assert_eq!(response.status(), [AttributeStatus::success()]);
        assert_eq!(response.to_le_stream().collect::<Vec<_>>(), [0x00]);
    }

    #[test]
    fn parses_success_response_through_frame_dispatch() {
        const CLUSTER_ID: u16 = 0x0006;
        let frame = Frame::parse(CLUSTER_ID, [0x18, 0x42, 0x07, 0x00].into_iter()).unwrap();
        let response = Response::try_from(frame.into_payload()).unwrap();
        assert!(response.is_success());
        assert_eq!(response.status(), [AttributeStatus::success()]);
    }

    #[test]
    fn preserves_failure_response_records() {
        const PAYLOAD: [u8; 8] = [0x86, 0x00, 0x34, 0x12, 0x8c, 0x01, 0x78, 0x56];
        let response = Response::from_le_stream(PAYLOAD.into_iter()).unwrap();
        assert!(!response.is_success());
        assert_eq!(
            response.status(),
            [
                AttributeStatus::new(Status::UnsupportedAttribute, Some(0x00), Some(0x1234))
                    .unwrap(),
                AttributeStatus::new(Status::UnreportableAttribute, Some(0x01), Some(0x5678))
                    .unwrap(),
            ]
        );
        assert_eq!(response.to_le_stream().collect::<Vec<_>>(), PAYLOAD);
    }

    #[test]
    fn rejects_empty_mixed_and_incomplete_reporting_responses() {
        const INVALID: &[&[u8]] = &[
            &[],
            &[0x86],
            &[0x86, 0x00],
            &[0x86, 0x00, 0x34],
            &[0x86, 0x02, 0x34, 0x12],
            &[0, 0],
            &[0, 0x86, 0, 0x34, 0x12],
            &[0x86, 0, 0x34, 0x12, 0],
        ];
        for wire in INVALID {
            assert!(Response::from_le_stream(wire.iter().copied()).is_none());
        }
        assert!(AttributeStatus::new(Status::UnsupportedAttribute, None, None).is_none());
        assert!(AttributeStatus::new(Status::Success, Some(0), Some(0x1234)).is_none());
        let failure = AttributeStatus::failure(
            Status::UnsupportedAttribute,
            super::ReportingDirection::Receive,
            0x1234,
        )
        .unwrap();
        assert!(
            Response::try_new(crate::storage::test_records([
                AttributeStatus::success(),
                failure
            ]))
            .is_none()
        );
        let success =
            Response::new(crate::storage::test_records([AttributeStatus::success()])).unwrap();
        assert_eq!(success.to_le_stream().collect::<Vec<_>>(), [0]);
    }

    #[test]
    fn reporting_response_constructor_canonicalizes_statuses() {
        let failure = AttributeStatus::failure(
            Status::UnsupportedAttribute,
            super::ReportingDirection::Send,
            0x1234,
        )
        .unwrap();
        let response = Response::from_statuses(crate::storage::test_records([
            AttributeStatus::success(),
            failure,
        ]));
        assert_eq!(response.status(), [failure]);
        assert_eq!(
            response.to_le_stream().collect::<Vec<_>>(),
            [0x86, 0, 0x34, 0x12]
        );
        let empty = Response::from_statuses(crate::storage::test_records([]));
        assert_eq!(empty.status(), [AttributeStatus::success()]);
        #[cfg(feature = "serde")]
        assert_eq!(
            serde_json::from_str::<Response>(r#"{"status":[]}"#).unwrap(),
            empty
        );
    }

    #[test]
    fn empty_configuration_is_rejected_by_constructors_and_wire_decoders() {
        use super::EmptyConfiguration;
        use crate::storage::test_records;

        assert_eq!(Send::try_new(test_records([])), Err(EmptyConfiguration));
        assert_eq!(Receive::try_new(test_records([])), Err(EmptyConfiguration));
        assert_eq!(
            Send::try_from_records(test_records([])),
            Err(EmptyConfiguration)
        );
        assert_eq!(
            Receive::try_from_records(test_records([])),
            Err(EmptyConfiguration)
        );
        assert!(Send::from_le_stream(core::iter::empty()).is_none());
        assert!(Receive::from_le_stream(core::iter::empty()).is_none());
    }

    #[cfg(feature = "serde")]
    #[test]
    fn both_serde_paths_reject_empty_configuration_requests() {
        const EMPTY: &str = r#"{"attributes":[]}"#;
        assert!(serde_json::from_str::<Send>(EMPTY).is_err());
        assert!(serde_json::from_str::<Receive>(EMPTY).is_err());
        assert!(
            Send::deserialize_compatible(&mut serde_json::Deserializer::from_str(EMPTY)).is_err()
        );
        assert!(
            Receive::deserialize_compatible(&mut serde_json::Deserializer::from_str(EMPTY))
                .is_err()
        );
    }

    #[test]
    fn configuration_lists_round_trip_at_and_above_255_records() {
        use core::fmt::Debug;

        use super::ReportingDirection;
        use crate::ReportingConfiguration;

        fn check_wire<T>(value: &T)
        where
            T: Clone + Debug + Eq + FromLeStream + ToLeStream,
        {
            let bytes: Vec<_> = value.clone().to_le_stream().collect();
            let decoded = T::from_le_stream_exact(bytes.iter().copied()).unwrap();
            assert_eq!(&decoded, value);
            assert!(T::from_le_stream_exact(bytes[..bytes.len() - 1].iter().copied()).is_err());
        }

        for count in [255_u16, 256] {
            let send = Send::try_new(
                (0..count)
                    .map(|id| {
                        Discrete::<Bool>::new(0, 60)
                            .try_into_configuration(id)
                            .unwrap()
                    })
                    .collect(),
            )
            .unwrap();
            let receive = Receive::try_new(
                (0..count)
                    .map(|id| AttributeReportingConfiguration::new(id, TIMEOUT_PERIOD))
                    .collect(),
            )
            .unwrap();
            let response = Response::new(
                (0..count)
                    .map(|id| {
                        AttributeStatus::failure(
                            Status::UnsupportedAttribute,
                            ReportingDirection::Send,
                            id,
                        )
                        .unwrap()
                    })
                    .collect(),
            )
            .unwrap();

            check_wire(&send);
            check_wire(&receive);
            check_wire(&response);

            #[cfg(feature = "serde")]
            {
                fn check_serde<T>(value: &T)
                where
                    T: Debug + Eq + serde::Serialize + serde::de::DeserializeOwned,
                {
                    let json = serde_json::to_vec(value).unwrap();
                    assert_eq!(&serde_json::from_slice::<T>(&json).unwrap(), value);
                }
                check_serde(&send);
                check_serde(&receive);
                check_serde(&response);
            }
        }
    }

    #[test]
    fn send_command_has_client_to_server_direction() {
        assert_eq!(Send::DIRECTION, Direction::ClientToServer);
    }

    #[test]
    fn receive_command_has_server_to_client_direction() {
        assert_eq!(Receive::DIRECTION, Direction::ServerToClient);
    }

    #[test]
    fn serializes_and_parses_send_command() {
        let attribute = on_off::SendReport::OnOff(Discrete::<Bool>::new(
            MINIMUM_REPORTING_INTERVAL,
            MAXIMUM_REPORTING_INTERVAL,
        ))
        .into();
        let command = Send::new(crate::storage::test_records([attribute]));
        let bytes: Vec<_> = command.clone().to_le_stream().collect();
        let mut expected = vec![Direction::ClientToServer as u8];
        expected.extend(SEND_ATTRIBUTE_ID.to_le_bytes());
        expected.push(SEND_ATTRIBUTE_DATA_TYPE);
        expected.extend(MINIMUM_REPORTING_INTERVAL.to_le_bytes());
        expected.extend(MAXIMUM_REPORTING_INTERVAL.to_le_bytes());

        assert_eq!(bytes, expected);
        assert_eq!(Send::from_le_stream(bytes.into_iter()), Some(command));
    }

    #[test]
    fn serializes_analog_reportable_change() {
        const REPORTABLE_CHANGE: u16 = 0x0506;

        let attribute = level::SendReport::CurrentFrequency(Analog::new(
            MINIMUM_REPORTING_INTERVAL,
            MAXIMUM_REPORTING_INTERVAL,
            Uint16::new(REPORTABLE_CHANGE),
        ))
        .into();
        let command = Send::new(crate::storage::test_records([attribute]));
        let bytes: Vec<_> = command.to_le_stream().collect();
        let mut expected = vec![Direction::ClientToServer as u8];
        expected.extend(ANALOG_SEND_ATTRIBUTE_ID.to_le_bytes());
        expected.push(<Uint16 as TypeId>::ID);
        expected.extend(MINIMUM_REPORTING_INTERVAL.to_le_bytes());
        expected.extend(MAXIMUM_REPORTING_INTERVAL.to_le_bytes());
        expected.extend(REPORTABLE_CHANGE.to_le_bytes());

        assert_eq!(bytes, expected);
    }

    #[test]
    fn serializes_and_parses_receive_command() {
        let attribute = AttributeReportingConfiguration::new(RECEIVE_ATTRIBUTE_ID, TIMEOUT_PERIOD);
        let command = Receive::new(crate::storage::test_records([attribute]));
        let bytes: Vec<_> = command.clone().to_le_stream().collect();
        let mut expected = vec![Direction::ServerToClient as u8];
        expected.extend(RECEIVE_ATTRIBUTE_ID.to_le_bytes());
        expected.extend(TIMEOUT_PERIOD.to_le_bytes());

        assert_eq!(bytes, expected);
        assert_eq!(Receive::from_le_stream(bytes.into_iter()), Some(command));
    }
    #[test]
    fn stop_and_default_reporting_zero_the_ignored_threshold() {
        use crate::ReportingConfiguration;

        const ATTRIBUTE: u16 = 6;
        const CHANGE: Uint16 = Uint16::new(42);
        for (minimum, maximum, expected_change) in
            [(10, u16::MAX, 0), (u16::MAX, 0, 0), (10, 0, 42)]
        {
            let prefix = [0, 6, 0, 0x21]
                .into_iter()
                .chain(minimum.to_le_bytes())
                .chain(maximum.to_le_bytes());
            let expected = prefix.clone().chain([expected_change, 0]);
            let attribute = Analog::new(minimum, maximum, CHANGE)
                .try_into_configuration(ATTRIBUTE)
                .unwrap();
            assert!(attribute.to_le_stream().eq(expected.clone()));

            let received = prefix.chain([42, 0]);
            let command = Send::from_le_stream(received).unwrap();
            assert!(command.to_le_stream().eq(expected));
        }
    }

    #[test]
    fn both_reporting_conversion_methods_check_the_datatype() {
        use crate::ReportingConfiguration;

        let change = Analog::new(0, 60, Uint16::new(42));
        let result = change.into_configuration(SEND_ATTRIBUTE_ID);
        assert_eq!(change.try_into_configuration(SEND_ATTRIBUTE_ID), result);
        assert_eq!(result.unwrap().attribute_data_type(), Uint16::ID);
    }

    #[test]
    fn reporting_parameters_reject_a_mismatched_datatype() {
        use crate::{ConfigurationError, ReportingConfiguration};

        assert_eq!(
            Analog::new(0, 60, Bool::TRUE).into_configuration(SEND_ATTRIBUTE_ID),
            Err(ConfigurationError::InvalidDatatype(Bool::ID))
        );
        assert_eq!(
            Discrete::<Uint16>::new(0, 60).try_into_configuration(SEND_ATTRIBUTE_ID),
            Err(ConfigurationError::InvalidDatatype(Uint16::ID))
        );
    }

    #[test]
    fn analog_reporting_requires_the_datatype_width() {
        use crate::{ConfigurationError, ReportingConfiguration};

        struct CustomThreshold(usize);

        impl TypeId for CustomThreshold {
            const ID: u8 = Uint16::ID;
        }

        impl ToLeStream for CustomThreshold {
            type Iter = core::iter::RepeatN<u8>;

            fn to_le_stream(self) -> Self::Iter {
                core::iter::repeat_n(0, self.0)
            }
        }

        const EXPECTED_WIDTH: usize = size_of::<u16>();
        let configure = |width| {
            Analog::new(
                MINIMUM_REPORTING_INTERVAL,
                MAXIMUM_REPORTING_INTERVAL,
                CustomThreshold(width),
            )
            .into_configuration(SEND_ATTRIBUTE_ID)
        };
        let invalid_width = Err(ConfigurationError::InvalidChangeWidth {
            expected: EXPECTED_WIDTH,
        });
        assert_eq!(configure(EXPECTED_WIDTH - 1), invalid_width);
        assert_eq!(configure(EXPECTED_WIDTH + 1), invalid_width);
        assert!(configure(EXPECTED_WIDTH).is_ok());
    }

    #[cfg(feature = "serde")]
    #[test]
    fn serde_validates_record_direction_and_reportable_change() {
        const RECEIVE: &str = r#"{"Receive":{"direction":1,"attribute_id":6,"timeout_period":60}}"#;
        const SEND: &str = r#"{"Send":{"direction":0,"attribute_id":6,"attribute_data_type":33,"minimum_reporting_interval":0,"maximum_reporting_interval":60,"reportable_change":[18,52]}}"#;
        let record: ConfigurationRecord = serde_json::from_str(RECEIVE).unwrap();
        assert_eq!(serde_json::to_string(&record).unwrap(), RECEIVE);
        assert_eq!(record.to_le_stream().collect::<Vec<_>>(), [1, 6, 0, 60, 0]);
        let wrong_direction = RECEIVE.replace(r#""direction":1"#, r#""direction":0"#);
        assert!(serde_json::from_str::<ConfigurationRecord>(&wrong_direction).is_err());

        let record: ConfigurationRecord = serde_json::from_str(SEND).unwrap();
        assert_eq!(serde_json::to_string(&record).unwrap(), SEND);
        assert_eq!(
            record.to_le_stream().collect::<Vec<_>>(),
            [0, 6, 0, 33, 0, 0, 60, 0, 18, 52]
        );
        let stopped = SEND.replace(":60,", ":65535,");
        let record: ConfigurationRecord = serde_json::from_str(&stopped).unwrap();
        assert!(
            record
                .to_le_stream()
                .eq([0, 6, 0, 33, 0, 0, 255, 255, 0, 0])
        );
        for invalid in [
            SEND.replace(r#""direction":0"#, r#""direction":1"#),
            SEND.replace("[18,52]", "[18]"),
            SEND.replace("[18,52]", "[18,52,0]"),
            SEND.replace(":33,", ":16,"),
            SEND.replace(":33,", ":255,"),
        ] {
            assert!(serde_json::from_str::<ConfigurationRecord>(&invalid).is_err());
        }
    }

    #[cfg(feature = "serde")]
    #[test]
    fn reporting_requests_read_legacy_and_tagged_json() {
        const LEGACY_RECEIVE: &str =
            r#"{"attributes":[{"direction":1,"attribute_id":6,"timeout_period":60}]}"#;
        const LEGACY_SEND: &str = r#"{"attributes":[{"direction":0,"attribute_id":6,"attribute_data_type":33,"minimum_reporting_interval":0,"maximum_reporting_interval":60,"reportable_change":[18,52]}]}"#;
        const MIXED: &str = r#"{"attributes":[{"Send":{"direction":0,"attribute_id":6,"attribute_data_type":16,"minimum_reporting_interval":0,"maximum_reporting_interval":60,"reportable_change":[]}},{"Receive":{"direction":1,"attribute_id":6,"timeout_period":60}}]}"#;
        const TAGGED_RECEIVE: &str =
            r#"{"attributes":[{"Receive":{"direction":1,"attribute_id":6,"timeout_period":60}}]}"#;
        let receive = Receive::deserialize_compatible(&mut serde_json::Deserializer::from_str(
            LEGACY_RECEIVE,
        ))
        .unwrap();
        assert_eq!(serde_json::to_string(&receive).unwrap(), TAGGED_RECEIVE);
        assert_eq!(
            serde_json::from_str::<Receive>(TAGGED_RECEIVE).unwrap(),
            receive
        );
        assert_eq!(
            receive.configurations().next().unwrap().timeout_period(),
            60
        );
        assert_eq!(receive.to_le_stream().collect::<Vec<_>>(), [1, 6, 0, 60, 0]);
        let send =
            Send::deserialize_compatible(&mut serde_json::Deserializer::from_str(LEGACY_SEND))
                .unwrap();
        let tagged_send = serde_json::to_string(&send).unwrap();
        assert!(tagged_send.starts_with(r#"{"attributes":[{"Send":"#));
        assert_eq!(serde_json::from_str::<Send>(&tagged_send).unwrap(), send);
        assert_eq!(send.configurations().next().unwrap().attribute_id(), 6);
        assert_eq!(
            send.to_le_stream().collect::<Vec<_>>(),
            [0, 6, 0, 33, 0, 0, 60, 0, 18, 52]
        );
        let mixed: Send = serde_json::from_str(MIXED).unwrap();
        assert_eq!(serde_json::to_string(&mixed).unwrap(), MIXED);
        assert_eq!(
            Send::deserialize_compatible(&mut serde_json::Deserializer::from_str(MIXED)).unwrap(),
            mixed
        );
        assert_eq!(mixed.configurations().count(), 1);
        assert_eq!(mixed.attributes().len(), 2);
        let invalid = LEGACY_SEND.replace("[18,52]", "[18]");
        assert!(
            Send::deserialize_compatible(&mut serde_json::Deserializer::from_str(&invalid))
                .is_err()
        );
    }

    #[cfg(feature = "serde")]
    #[test]
    fn nested_legacy_json_imports_and_writes_tagged_data() {
        use crate::basic::DateCode;

        #[derive(Debug, Eq, PartialEq, serde::Deserialize, serde::Serialize)]
        struct Stored {
            #[serde(deserialize_with = "Send::deserialize_compatible")]
            send: Send,
            #[serde(deserialize_with = "Receive::deserialize_compatible")]
            receive: Receive,
            #[serde(deserialize_with = "DateCode::deserialize_compatible")]
            date: DateCode,
            revision: u8,
        }

        const FLAT: &str = r#"{"send":{"attributes":[{"direction":0,"attribute_id":6,"attribute_data_type":16,"minimum_reporting_interval":0,"maximum_reporting_interval":60,"reportable_change":[]}]},"receive":{"attributes":[{"direction":1,"attribute_id":6,"timeout_period":60}]},"date":{"date":"2006-08-14","custom":"Custom"},"revision":1}"#;
        const TAGGED: &str = r#"{"send":{"attributes":[{"Send":{"direction":0,"attribute_id":6,"attribute_data_type":16,"minimum_reporting_interval":0,"maximum_reporting_interval":60,"reportable_change":[]}}]},"receive":{"attributes":[{"Receive":{"direction":1,"attribute_id":6,"timeout_period":60}}]},"date":{"Dated":{"date":"2006-08-14","custom":"Custom"}},"revision":1}"#;

        let stored: Stored = serde_json::from_str(FLAT).unwrap();
        assert_eq!(serde_json::from_str::<Stored>(TAGGED).unwrap(), stored);
        assert_eq!(serde_json::to_string(&stored).unwrap(), TAGGED);

        let conflicting_fields = FLAT.replace(
            r#""timeout_period":60"#,
            r#""timeout_period":60,"attribute_data_type":16"#,
        );
        assert!(serde_json::from_str::<Stored>(&conflicting_fields).is_err());
        let conflicting_tag = TAGGED.replace(
            r#""Receive":{"direction":1"#,
            r#""attribute_id":1,"Receive":{"direction":1"#,
        );
        assert!(serde_json::from_str::<Stored>(&conflicting_tag).is_err());
    }

    #[test]
    fn a_no_data_record_does_not_hide_the_remaining_configuration() {
        const ON_OFF_CLUSTER: u16 = 0x0006;
        const PAYLOAD: [u8; 13] = [0, 6, 0, 0x00, 0, 0, 60, 0, 1, 7, 0, 60, 0];
        let frame = Frame::parse(
            ON_OFF_CLUSTER,
            [0x00, 0x42, 0x06].into_iter().chain(PAYLOAD),
        )
        .unwrap();
        let command = Send::try_from(frame.into_payload()).unwrap();
        let [
            ConfigurationRecord::Send(no_data),
            ConfigurationRecord::Receive(receive),
        ] = command.attributes()
        else {
            panic!("expected two separate records");
        };
        assert_eq!(no_data.attribute_id(), 6);
        assert_eq!(no_data.attribute_data_type(), 0x00);
        assert_eq!(receive.attribute_id(), 7);
        #[cfg(feature = "serde")]
        assert_eq!(
            serde_json::from_str::<Send>(&serde_json::to_string(&command).unwrap()).unwrap(),
            command
        );
        assert!(command.to_le_stream().eq(PAYLOAD));
    }

    #[test]
    fn composite_configuration_is_a_separate_unreportable_record() {
        const ATTRIBUTE_ID: u16 = 0x1234;
        const COMPOSITE_DATATYPES: [u8; 4] = [0x48, 0x4c, 0x50, 0x51];
        for datatype in COMPOSITE_DATATYPES {
            let payload = [0, 0x34, 0x12, datatype, 0, 0, 60, 0, 1, 0x35, 0x12, 1, 0];
            let frame =
                Frame::parse(0x0006, [0x00, 0x42, 0x06].into_iter().chain(payload)).unwrap();
            let command = Send::try_from(frame.into_payload()).unwrap();
            let [
                ConfigurationRecord::Send(composite),
                ConfigurationRecord::Receive(receive),
            ] = command.attributes()
            else {
                panic!("expected separate configuration records");
            };
            assert_eq!(composite.attribute_id(), ATTRIBUTE_ID);
            assert_eq!(composite.attribute_data_type(), datatype);
            assert_eq!(receive.attribute_id(), ATTRIBUTE_ID + 1);
            #[cfg(feature = "serde")]
            {
                let json = serde_json::to_string(&command).unwrap();
                assert_eq!(serde_json::from_str::<Send>(&json).unwrap(), command);
            }
            assert!(command.to_le_stream().eq(payload));
        }
    }

    #[test]
    fn mixed_reporting_records_are_framed_by_record_direction() {
        const SEND_DISCRETE: [u8; 8] = [0, 1, 0, 0x10, 2, 0, 60, 0];
        const RECEIVE: [u8; 5] = [1, 2, 0, 120, 0];
        const SEND_ANALOG: [u8; 10] = [0, 3, 0, 0x21, 2, 0, 60, 0, 0x34, 0x12];
        let payload: Vec<_> = SEND_DISCRETE
            .into_iter()
            .chain(RECEIVE)
            .chain(SEND_ANALOG)
            .collect();

        let command = Send::from_le_stream(payload.iter().copied()).unwrap();
        assert!(matches!(
            command.attributes(),
            [
                ConfigurationRecord::Send(_),
                ConfigurationRecord::Receive(_),
                ConfigurationRecord::Send(_)
            ]
        ));
        assert_eq!(command.to_le_stream().collect::<Vec<_>>(), payload);

        for control in [0x00, 0x08] {
            let frame = Frame::parse(
                0x0006,
                [control, 0x42, 0x06]
                    .into_iter()
                    .chain(payload.iter().copied()),
            )
            .unwrap();
            match frame.into_payload() {
                crate::Cluster::Global(crate::global::Command::ConfigureReportingSend(command)) => {
                    assert_eq!(control, 0x00);
                    assert_eq!(command.attributes().len(), 3);
                }
                crate::Cluster::Global(crate::global::Command::ConfigureReportingReceive(
                    command,
                )) => {
                    assert_eq!(control, 0x08);
                    assert_eq!(command.attributes().len(), 3);
                }
                _ => panic!("expected reporting configuration"),
            }
        }

        assert!(Send::from_le_stream(payload[..payload.len() - 1].iter().copied()).is_none());
        assert!(Send::from_le_stream([2, 1, 0].into_iter()).is_none());
        assert!(Frame::parse(0x0006, [0x10, 0x42, 0x07, 0x00].into_iter()).is_ok());
    }
}
