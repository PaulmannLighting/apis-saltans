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
    Response {
        Global;
        command_id: 0x09;
        direction: Direction::ServerToClient;
        parse_direction: crate::ParseDirection::Both;
        => crate::global::ReadReportingConfigurationResponse;
        fields {
            records: Records<Status>,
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
                Some(Self { records: crate::storage::read_records(bytes)? })
            }
        }
    }
}
