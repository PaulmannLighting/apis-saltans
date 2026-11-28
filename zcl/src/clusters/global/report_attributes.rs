//! Report Attributes Command.

use zb_core::Direction;

pub use self::attribute_report::AttributeReport;
use crate::macros::zcl_command;
use crate::storage::Records;

mod attribute_report;

zcl_command! {
    /// Report Attributes Command.
    Command {
        Global;
        command_id: 0x0A;
        direction: Direction::ServerToClient;
        => crate::global::ReportAttributes;
        fields {
            reports: Records<AttributeReport>,
        }

        getters {
            /// Returns the attribute reports of the command.
            #[must_use]
            pub fn into_reports(self) -> Records<AttributeReport> {
                self.reports
            }
        }
    }
}

zcl_command! {
    /// Report attributes hosted by a client cluster to its server peer.
    ClientCommand {
        Global;
        command_id: 0x0A;
        direction: Direction::ClientToServer;
        => crate::global::ReportClientAttributes;
        fields {
            reports: Records<AttributeReport>,
        }

        getters {
            /// Returns the attribute reports of the command.
            #[must_use]
            pub fn into_reports(self) -> Records<AttributeReport> {
                self.reports
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use alloc::vec::Vec;

    use le_stream::ToLeStream;

    use super::{ClientCommand, Command};
    use crate::{Frame, UnsequencedFrame};

    #[test]
    fn reports_client_attributes_in_their_wire_direction() {
        const WIRE: [u8; 7] = [0x10, 0x42, 0x0a, 0x06, 0x00, 0x30, 0x03];
        let payload = Frame::parse(0x0019, WIRE.into_iter())
            .unwrap()
            .into_payload();
        assert!(Command::try_from(payload.clone()).is_err());
        let client = ClientCommand::try_from(payload).unwrap();
        let encoded = UnsequencedFrame::try_from_command(client)
            .unwrap()
            .with_disable_default_response(true)
            .into_frame(0x42);
        assert_eq!(encoded.to_le_stream().collect::<Vec<_>>(), WIRE);
    }
}
