//! Write Attributes No Response Command.

use core::ops::Deref;

use zb_core::Direction;

pub use super::write_attributes::{Record, Response, Status};
use crate::macros::zcl_command;
use crate::storage::Records;

zcl_command! {
    /// Write Attributes No Response Command.
    Command {
        Global;
        command_id: 0x05;
        direction: Direction::ClientToServer;
        parse_direction: crate::ParseDirection::Both;
        response: Response;
        => crate::global::WriteAttributesNoResponse;
        non_empty_records {
            records: Records<Record>,
        }
    }
}

impl Deref for Command {
    type Target = [Record];

    fn deref(&self) -> &Self::Target {
        &self.records
    }
}
