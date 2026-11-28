//! Write Attributes Undivided Command.

use core::ops::Deref;

use zb_core::Direction;

pub use super::write_attributes::{Record, Response, Status};
use crate::macros::zcl_command;
use crate::storage::Records;

zcl_command! {
    /// Write Attributes Undivided Command.
    Command {
        Global;
        command_id: 0x03;
        direction: Direction::ClientToServer;
        parse_direction: crate::ParseDirection::Both;
        response: Response;
        => crate::global::WriteAttributesUndivided;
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
