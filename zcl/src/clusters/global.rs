//! General commands that are not specific to any cluster.

use self::configure_reporting::Receive;
use self::default_response::DefaultResponse;
use crate::macros::zcl_command_enum;

mod attribute_value;
pub mod configure_reporting;
pub mod default_response;
pub mod discover_attributes;
pub mod discover_attributes_extended;
pub mod discover_commands_generated;
pub mod discover_commands_received;
pub mod read_attributes;
pub mod read_attributes_structured;
pub mod read_reporting_configuration;
pub mod report_attributes;
pub mod selector;
pub mod write_attributes;
pub mod write_attributes_no_response;
pub mod write_attributes_structured;
pub mod write_attributes_undivided;

pub use self::selector::Selector;

// Available global commands.
zcl_command_enum! {
    Global;
    ReadAttributes(read_attributes::Command),
    ReadAttributesResponse(read_attributes::Response),
    WriteAttributes(write_attributes::Command),
    WriteAttributesUndivided(write_attributes_undivided::Command),
    WriteAttributesResponse(write_attributes::Response),
    WriteAttributesNoResponse(write_attributes_no_response::Command),
    ConfigureReportingSend(configure_reporting::Send),
    ConfigureReportingReceive(Receive),
    ConfigureReportingResponse(configure_reporting::Response),
    ReadReportingConfiguration(read_reporting_configuration::Command),
    ReadReportingConfigurationResponse(read_reporting_configuration::Response),
    ReportAttributes(report_attributes::Command),
    ReportClientAttributes(report_attributes::ClientCommand),
    DefaultResponse(DefaultResponse),
    DiscoverAttributes(discover_attributes::Command),
    DiscoverAttributesResponse(discover_attributes::Response),
    ReadAttributesStructured(read_attributes_structured::Command),
    WriteAttributesStructured(write_attributes_structured::Command),
    WriteAttributesStructuredResponse(write_attributes_structured::Response),
    DiscoverCommandsReceived(discover_commands_received::Command),
    DiscoverCommandsReceivedResponse(discover_commands_received::Response),
    DiscoverClientCommandsReceived(discover_commands_received::ClientCommand),
    DiscoverClientCommandsReceivedResponse(discover_commands_received::ClientResponse),
    DiscoverCommandsGenerated(discover_commands_generated::Command),
    DiscoverClientCommandsGenerated(discover_commands_generated::ClientCommand),
    DiscoverCommandsGeneratedResponse(discover_commands_generated::Response),
    DiscoverClientCommandsGeneratedResponse(discover_commands_generated::ClientResponse),
    DiscoverAttributesExtended(discover_attributes_extended::Command),
    DiscoverAttributesExtendedResponse(discover_attributes_extended::Response),
}

/// Return the threshold length of a reportable datatype, including zero for discrete types.
pub(crate) const fn reportable_change_width(datatype: u8) -> Option<usize> {
    match datatype {
        0x08..=0x10 | 0x18..=0x1f | 0x30..=0x31 | 0x41..=0x44 | 0xe8..=0xea | 0xf0..=0xf1 => {
            Some(0)
        }
        0x20..=0x27 => Some((datatype - 0x20 + 1) as usize),
        0x28..=0x2f => Some((datatype - 0x28 + 1) as usize),
        0x38 => Some(2),
        0x39 | 0xe0..=0xe2 => Some(4),
        0x3a => Some(8),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use alloc::boxed::Box;

    use le_stream::FromLeStream;
    use zb_core::types::Type;

    use super::{
        read_attributes, read_attributes_structured, write_attributes,
        write_attributes_no_response, write_attributes_structured, write_attributes_undivided,
    };
    use crate::{Cluster, Frame};

    #[test]
    fn attribute_requests_require_at_least_one_record() {
        use crate::Command;

        const CLUSTER: u16 = 0x0006;
        const REQUESTS: [u8; 6] = [
            read_attributes::Command::ID,
            write_attributes::Command::ID,
            write_attributes_undivided::Command::ID,
            write_attributes_no_response::Command::ID,
            read_attributes_structured::Command::ID,
            write_attributes_structured::Command::ID,
        ];
        for command_id in REQUESTS {
            for control in [0x00, 0x08] {
                assert!(Frame::parse(CLUSTER, [control, 0x42, command_id].into_iter()).is_err());
            }
        }
        assert!(read_attributes::Command::try_new(Box::default()).is_none());
        assert!(write_attributes::Command::try_new(Box::default()).is_none());
        assert!(write_attributes_undivided::Command::try_new(Box::default()).is_none());
        assert!(write_attributes_no_response::Command::try_new(Box::default()).is_none());
        assert!(read_attributes_structured::Command::try_new(Box::default()).is_none());
        assert!(write_attributes_structured::Command::try_new(Box::default()).is_none());
    }

    #[cfg(feature = "serde")]
    #[test]
    fn serde_attribute_requests_require_records_and_keep_the_existing_fields() {
        use serde_json::{Value, json};

        fn check<T>(empty: &Value, valid: &Value)
        where
            T: serde::Serialize + serde::de::DeserializeOwned,
        {
            assert!(serde_json::from_value::<T>(empty.clone()).is_err());
            let command = serde_json::from_value::<T>(valid.clone()).unwrap();
            assert_eq!(&serde_json::to_value(command).unwrap(), valid);
        }

        let empty = json!({"records": []});
        let write = json!({"records": [{"id": 4660, "typ": "NoData"}]});
        let selector = json!({"operation": 0, "indexes": []});
        let structured_read = json!({"records": [{"attribute_id": 4660, "selector": selector}]});
        let structured_write =
            json!({"records": [{"attribute_id": 4660, "selector": selector, "data": "NoData"}]});

        check::<read_attributes::Command>(
            &json!({"attribute_ids": []}),
            &json!({"attribute_ids": [4660]}),
        );
        check::<write_attributes::Command>(&empty, &write);
        check::<write_attributes_undivided::Command>(&empty, &write);
        check::<write_attributes_no_response::Command>(&empty, &write);
        check::<read_attributes_structured::Command>(&empty, &structured_read);
        check::<write_attributes_structured::Command>(&empty, &structured_write);
    }

    #[test]
    fn foundation_commands_reject_unknown_attribute_values() {
        const CLUSTER: u16 = 0x0006;
        const UNKNOWN: u8 = 0xff;
        const NO_DATA: u8 = 0x00;
        const COMMANDS: &[&[u8]] = &[
            &[0x08, 0x42, 0x01, 0x34, 0x12, 0x00],
            &[0x00, 0x42, 0x02, 0x34, 0x12],
            &[0x00, 0x42, 0x03, 0x34, 0x12],
            &[0x00, 0x42, 0x05, 0x34, 0x12],
            &[0x08, 0x42, 0x0a, 0x34, 0x12],
            &[0x00, 0x42, 0x0f, 0x34, 0x12, 0x00],
        ];
        for prefix in COMMANDS {
            assert!(Frame::parse(CLUSTER, prefix.iter().copied().chain([UNKNOWN])).is_err());
            assert!(Frame::parse(CLUSTER, prefix.iter().copied().chain([NO_DATA])).is_ok());
        }
        assert_eq!(
            Type::from_le_stream([UNKNOWN].into_iter()),
            Some(Type::Unknown)
        );
    }

    #[cfg(feature = "serde")]
    #[test]
    fn serde_attribute_values_keep_the_existing_shape_and_reject_unknown() {
        use super::read_attributes::ReadAttributesStatus;
        use super::report_attributes::AttributeReport;
        use super::{Selector, write_attributes, write_attributes_structured};

        const ID: u16 = 0x1234;
        let selector = Selector::from_le_stream([0].into_iter()).unwrap();
        let selector_json = serde_json::to_value(&selector).unwrap();
        let read = serde_json::json!({"attribute_id": ID, "data": {"Ok": "NoData"}});
        let status = serde_json::from_value::<ReadAttributesStatus>(read.clone()).unwrap();
        assert_eq!(serde_json::to_value(status).unwrap(), read);
        let write = write_attributes::Record::new(ID, Type::NoData);
        assert_eq!(
            serde_json::to_value(write).unwrap(),
            serde_json::json!({"id": ID, "typ": "NoData"})
        );

        assert!(
            serde_json::from_value::<ReadAttributesStatus>(
                serde_json::json!({"attribute_id": ID, "data": {"Ok": "Unknown"}}),
            )
            .is_err()
        );
        assert!(
            serde_json::from_value::<write_attributes::Record>(
                serde_json::json!({"id": ID, "typ": "Unknown"}),
            )
            .is_err()
        );
        assert!(serde_json::from_value::<write_attributes_structured::Record>(
            serde_json::json!({"attribute_id": ID, "selector": selector_json, "data": "Unknown"}),
        ).is_err());
        assert!(
            serde_json::from_value::<AttributeReport>(
                serde_json::json!({"attribute_id": ID, "data": "Unknown"}),
            )
            .is_err()
        );
        assert!(write_attributes::Record::try_new(ID, Type::Unknown).is_none());
        assert!(
            write_attributes_structured::Record::try_new(ID, selector, Type::Unknown).is_none()
        );
        assert!(AttributeReport::try_new(ID, Type::Unknown).is_none());
    }

    #[cfg(feature = "serde")]
    #[test]
    fn serde_preserves_allocator_backed_attribute_payloads() {
        use le_stream::ToLeStream;

        use super::read_attributes::ReadAttributesStatus;
        use super::write_attributes::Record;

        const ID: u16 = 0x1234;
        const LENGTH: u16 = 257;
        const LONG_OCTET_STRING: u8 = 0x43;
        let octets = core::iter::repeat_n(0xab, usize::from(LENGTH));
        let value_wire = core::iter::once(LONG_OCTET_STRING)
            .chain(LENGTH.to_le_bytes())
            .chain(octets.clone());
        let value = Type::from_le_stream_exact(value_wire.clone()).unwrap();
        let legacy_value =
            serde_json::json!({"LongOctetString": octets.collect::<alloc::vec::Vec<_>>()});

        let write = Record::try_new(ID, value).unwrap();
        let write_json = serde_json::json!({"id": ID, "typ": legacy_value});
        assert_eq!(serde_json::to_value(&write).unwrap(), write_json);
        assert_eq!(serde_json::from_value::<Record>(write_json).unwrap(), write);
        assert!(
            write
                .to_le_stream()
                .eq(ID.to_le_bytes().into_iter().chain(value_wire.clone()))
        );

        let read_wire = ID.to_le_bytes().into_iter().chain([0]).chain(value_wire);
        let read = ReadAttributesStatus::from_le_stream_exact(read_wire.clone()).unwrap();
        let read_json = serde_json::json!({"attribute_id": ID, "data": {"Ok": legacy_value}});
        assert_eq!(serde_json::to_value(&read).unwrap(), read_json);
        assert_eq!(
            serde_json::from_value::<ReadAttributesStatus>(read_json).unwrap(),
            read
        );
        assert!(read.to_le_stream().eq(read_wire));
    }

    #[test]
    fn foundation_attribute_commands_accept_either_frame_direction() {
        const OTA_CLUSTER: u16 = 0x0019;
        const IMAGE_UPGRADE_STATUS: [u8; 2] = [0x06, 0x00];
        const COMMANDS: &[(u8, &[u8])] = &[
            (0x00, &IMAGE_UPGRADE_STATUS),
            (0x01, &[0x06, 0x00, 0x00, 0x30, 0x06]),
            (0x02, &[0x06, 0x00, 0x30, 0x06]),
            (0x03, &[0x06, 0x00, 0x30, 0x06]),
            (0x04, &[0x00]),
            (0x05, &[0x06, 0x00, 0x30, 0x06]),
            (0x08, &[0x00, 0x06, 0x00]),
            (0x09, &[0x00, 0x01, 0x06, 0x00, 60, 0]),
            (0x0c, &[0x06, 0x00, 0x01]),
            (0x0d, &[0x01, 0x06, 0x00, 0x30]),
            (0x0e, &[0x06, 0x00, 0x00]),
            (0x0f, &[0x06, 0x00, 0x00, 0x30, 0x06]),
            (0x10, &[0x00]),
            (0x15, &[0x06, 0x00, 0x01]),
            (0x16, &[0x01, 0x06, 0x00, 0x30, 0x01]),
        ];
        for &(id, payload) in COMMANDS {
            for control in [0x00, 0x08] {
                let wire = [control, 0x42, id]
                    .into_iter()
                    .chain(payload.iter().copied());
                let frame = Frame::parse(OTA_CLUSTER, wire.clone()).unwrap_or_else(|error| {
                    panic!("command {id:#04x}, control {control:#04x}: {error}")
                });
                assert_eq!(frame.header().command_id(), id);
                assert_eq!(frame.header().control().bits(), control);
                assert!(matches!(frame.into_payload(), Cluster::Global(_)));
            }
        }
    }
}
