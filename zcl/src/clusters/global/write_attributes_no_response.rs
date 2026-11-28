//! Write Attributes No Response Command.

use core::ops::Deref;

use zb_core::Direction;

/// Response payload used by Write Attributes and Write Attributes Undivided.
pub use super::write_attributes::Response;
pub use super::write_attributes::{Record, Status};
use crate::macros::zcl_command;
use crate::storage::Records;

zcl_command! {
    /// Write Attributes No Response Command.
    ///
    /// Send this command without waiting for a ZCL response. Outgoing frames
    /// built from this command disable default responses.
    ///
    /// ```compile_fail
    /// use apis_saltans_zcl::{Cluster, global::write_attributes_no_response::Command};
    /// use zb_core::ExpectResponse;
    ///
    /// fn requires_reply<C: ExpectResponse<Cluster>>() {}
    /// requires_reply::<Command>();
    /// ```
    Command {
        Global;
        command_id: 0x05;
        direction: Direction::ClientToServer;
        parse_direction: crate::ParseDirection::Both;
        disable_default_response: true;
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

#[cfg(test)]
mod tests {
    use le_stream::FromLeStream;

    use super::Command;
    use crate::UnsequencedFrame;

    #[test]
    fn outgoing_write_disables_default_responses() {
        const PAYLOAD: [u8; 4] = [0x34, 0x12, 0x10, 0x01];
        let command = Command::from_le_stream_exact(PAYLOAD.into_iter()).unwrap();
        let frame = UnsequencedFrame::from_command(command);

        assert!(frame.header().control().disable_default_response());
        assert_eq!(frame.payload().as_ref(), PAYLOAD);
    }
}
