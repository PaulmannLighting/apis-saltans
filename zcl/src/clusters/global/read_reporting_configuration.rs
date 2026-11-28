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

        getters {
            /// Return the requested reporting-configuration records.
            #[must_use]
            pub fn records(&self) -> &[Record] {
                &self.records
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
