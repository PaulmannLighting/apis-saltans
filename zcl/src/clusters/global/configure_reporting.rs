//! Reporting configuration commands for the Global cluster.

use num_enum::TryFromPrimitive;
use zb_core::Direction;

pub use self::attribute_status::AttributeStatus;
pub use self::receive::Command as Receive;
pub use self::record::ConfigurationRecord;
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
    ///
    /// Records are preserved without validating response-level protocol constraints.
    Response {
        Global;
        command_id: 0x07;
        direction: Direction::ServerToClient;
        parse_direction: crate::ParseDirection::Both;
        => crate::global::ConfigureReportingResponse;
        fields {
            status: Records<AttributeStatus>,
        }

        getters {
            /// Returns attribute status records.
            ///
            /// Records retain their original order, including mixed successes and failures.
            #[must_use]
            pub fn status(&self) -> &[AttributeStatus] {
                &self.status
            }

            /// Returns whether all records indicate success, including an empty list.
            #[must_use]
            pub fn is_success(&self) -> bool {
                self.status.iter().all(|record| record.status() == Status::Success as u8)
            }
        }

    }
}

#[cfg(test)]
#[cfg_attr(
    feature = "alloc",
    allow(
        clippy::unnecessary_fallible_conversions,
        reason = "shared tests cover fallible bounded conversions"
    )
)]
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
                AttributeStatus::new(Status::UnsupportedAttribute, Some(0x00), Some(0x1234)),
                AttributeStatus::new(Status::UnreportableAttribute, Some(0x01), Some(0x5678)),
            ]
        );
        assert_eq!(response.to_le_stream().collect::<Vec<_>>(), PAYLOAD);
    }

    #[test]
    fn parses_mixed_records_and_serializes_success_without_fields() {
        const PAYLOAD: [u8; 9] = [0x00, 0x01, 0x34, 0x12, 0x86, 0x00, 0x78, 0x56, 0x00];
        let response = Response::from_le_stream(PAYLOAD.into_iter()).unwrap();
        assert_eq!(response.status().len(), 3);
        assert_eq!(response.status()[0].direction(), Some(0x01));
        assert_eq!(response.status()[0].attribute_id(), Some(0x1234));
        assert_eq!(
            response.status()[1],
            AttributeStatus::new(Status::UnsupportedAttribute, Some(0x00), Some(0x5678))
        );
        assert_eq!(response.status()[2], AttributeStatus::success());
        assert!(!response.is_success());
        assert_eq!(
            Response::new(crate::storage::test_records(
                response.status().iter().copied()
            )),
            response
        );
        assert_eq!(
            response.to_le_stream().collect::<Vec<_>>(),
            [0x00, 0x86, 0x00, 0x78, 0x56, 0x00],
        );
    }

    #[test]
    fn accepts_empty_response_and_missing_optional_fields() {
        const PAYLOADS: &[&[u8]] = &[&[], &[0x86], &[0x86, 0x00], &[0x86, 0x00, 0x34, 0x12, 0x8c]];
        for payload in PAYLOADS {
            let response = Response::from_le_stream(payload.iter().copied()).unwrap();
            let records =
                crate::storage::Records::<AttributeStatus>::from_le_stream(payload.iter().copied())
                    .unwrap();
            assert_eq!(response.status(), &*records);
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
        .try_into()
        .expect("configuration fits");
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
        .try_into()
        .expect("configuration fits");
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
