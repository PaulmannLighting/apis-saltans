//! Read Reporting Configuration Command and Response.

use zb_core::Direction;

pub use self::record::Record;
pub use self::status::{InvalidReportingRecord, ReportedConfiguration, Status};
use crate::macros::zcl_command;
use crate::storage::Records;

mod record;
mod status;

zcl_command! {
    /// Read Reporting Configuration Command.
    #[cfg_attr(feature = "serde", serde(try_from = "CommandFields"))]
    Command {
        Global;
        command_id: 0x08;
        direction: Direction::ClientToServer;
        parse_direction: crate::ParseDirection::Both;
        response: Response;
        => crate::global::ReadReportingConfiguration;
        fields {
            records: Records<Record>,
        }

        constructor {
            /// Creates a request with at least one attribute record.
            ///
            /// # Panics
            /// Panics if `records` is empty. Use [`Self::try_new`] for untrusted input.
            #[must_use]
            pub const fn new(records: Records<Record>) -> Self {
                assert!(!records.is_empty(), "a Read Reporting Configuration request needs records");
                Self { records }
            }

            /// Creates a request, returning `None` for an empty record list.
            #[must_use]
            pub fn try_new(records: Records<Record>) -> Option<Self> {
                (!records.is_empty()).then_some(Self { records })
            }
        }

        getters {
            /// Return the requested reporting-configuration records.
            #[must_use]
            pub fn records(&self) -> &[Record] {
                &self.records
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

zcl_command! {
    /// Read Reporting Configuration Response Command.
    #[cfg_attr(feature = "serde", serde(try_from = "ResponseFields"))]
    Response {
        Global;
        command_id: 0x09;
        direction: Direction::ServerToClient;
        parse_direction: crate::ParseDirection::Both;
        => crate::global::ReadReportingConfigurationResponse;
        fields {
            records: Records<Status>,
        }

        constructor {
            /// Creates a response with at least one reporting status record.
            ///
            /// # Panics
            /// Panics if `records` is empty. Use [`Self::try_new`] for untrusted input.
            #[must_use]
            pub const fn new(records: Records<Status>) -> Self {
                assert!(!records.is_empty(), "a Read Reporting Configuration response needs records");
                Self { records }
            }

            /// Creates a response, returning `None` for an empty record list.
            #[must_use]
            pub fn try_new(records: Records<Status>) -> Option<Self> {
                (!records.is_empty()).then_some(Self { records })
            }
        }

        getters {
            /// Return the reporting-configuration status records.
            #[must_use]
            pub fn records(&self) -> &[Status] {
                &self.records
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
#[serde(rename = "Command")]
struct CommandFields {
    records: Records<Record>,
}

#[cfg(feature = "serde")]
impl TryFrom<CommandFields> for Command {
    type Error = &'static str;

    fn try_from(fields: CommandFields) -> Result<Self, Self::Error> {
        Self::try_new(fields.records).ok_or("a Read Reporting Configuration request needs records")
    }
}

#[cfg(feature = "serde")]
#[derive(serde::Deserialize)]
#[serde(rename = "Response")]
struct ResponseFields {
    records: Records<Status>,
}

#[cfg(feature = "serde")]
impl TryFrom<ResponseFields> for Response {
    type Error = &'static str;

    fn try_from(fields: ResponseFields) -> Result<Self, Self::Error> {
        Self::try_new(fields.records).ok_or("a Read Reporting Configuration response needs records")
    }
}

#[cfg(test)]
mod tests {
    use le_stream::ToLeStream;

    use super::{Command, Record};
    use crate::Frame;

    const CLUSTER: u16 = 0x0006;
    const REQUEST_HEADER: [u8; 3] = [0x00, 0x42, 0x08];
    const PAYLOAD: [u8; 6] = [0, 0x34, 0x12, 1, 0x78, 0x56];

    #[test]
    fn read_reporting_requests_require_records_with_defined_directions() {
        const RESERVED: u8 = 2;
        assert!(Frame::parse(CLUSTER, REQUEST_HEADER.into_iter()).is_err());
        assert!(Command::try_new(alloc::boxed::Box::new([])).is_none());
        assert!(Record::try_new(RESERVED, 0x1234).is_none());
        for invalid_record in [[RESERVED, 0x34, 0x12].as_slice(), &[0, 0x34]] {
            assert!(
                Frame::parse(
                    CLUSTER,
                    REQUEST_HEADER
                        .into_iter()
                        .chain(invalid_record.iter().copied())
                )
                .is_err()
            );
            assert!(
                Frame::parse(
                    CLUSTER,
                    REQUEST_HEADER
                        .into_iter()
                        .chain(PAYLOAD)
                        .chain(invalid_record.iter().copied())
                )
                .is_err()
            );
        }

        let frame = Frame::parse(CLUSTER, REQUEST_HEADER.into_iter().chain(PAYLOAD)).unwrap();
        let command = Command::try_from(frame.into_payload()).unwrap();
        assert_eq!(
            command.records(),
            [Record::new(0, 0x1234), Record::new(1, 0x5678)]
        );
        assert!(command.to_le_stream().eq(PAYLOAD));
    }

    #[cfg(feature = "serde")]
    #[test]
    fn serde_read_reporting_requests_keep_numeric_directions() {
        let valid = serde_json::json!({"records": [{"direction": 1, "attribute_id": 4660}]});
        let command = serde_json::from_value::<Command>(valid.clone()).unwrap();
        assert_eq!(serde_json::to_value(&command).unwrap(), valid);
        assert!(command.to_le_stream().eq([1, 0x34, 0x12]));
        for invalid in [
            serde_json::json!({"records": []}),
            serde_json::json!({"records": [{"direction": 2, "attribute_id": 4660}]}),
        ] {
            assert!(serde_json::from_value::<Command>(invalid).is_err());
        }
        assert!(
            serde_json::from_value::<Record>(
                serde_json::json!({"direction": 255, "attribute_id": 4660})
            )
            .is_err()
        );
    }
}
