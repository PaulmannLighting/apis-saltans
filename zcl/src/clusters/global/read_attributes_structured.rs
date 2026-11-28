//! Read Attributes Structured Command.

use zb_core::Direction;

pub use self::record::Record;
use super::read_attributes::Response;
use crate::macros::zcl_command;
use crate::storage::Records;

mod record;

zcl_command! {
    /// Read Attributes Structured Command.
    Command {
        Global;
        command_id: 0x0e;
        direction: Direction::ClientToServer;
        parse_direction: crate::ParseDirection::Both;
        response: Response;
        => crate::global::ReadAttributesStructured;
        non_empty_records {
            records: Records<Record>,
        }

        getters {
            /// Return the structured attribute read records.
            #[must_use]
            pub fn records(&self) -> &[Record] {
                &self.records
            }
        }
    }
}
