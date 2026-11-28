//! Discover Attributes Command and Response.

use zb_core::Direction;

pub use self::attribute_information::AttributeInformation;
use crate::macros::zcl_command;
use crate::storage::Records;

mod attribute_information;

zcl_command! {
    /// Discover Attributes Command.
    Command {
        Global;
        command_id: 0x0c;
        direction: Direction::ClientToServer;
        parse_direction: crate::ParseDirection::Both;
        response: Response;
        => crate::global::DiscoverAttributes;
        fields {
            start_attribute_id: u16,
            maximum_attribute_ids: u8,
        }
    }
}

zcl_command! {
    /// Discover Attributes Response Command.
    Response {
        Global;
        command_id: 0x0d;
        direction: Direction::ServerToClient;
        parse_direction: crate::ParseDirection::Both;
        => crate::global::DiscoverAttributesResponse;
        fields {
            discovery_complete: u8,
            attributes: Records<AttributeInformation>,
        }

        getters {
            /// Return whether attribute discovery is complete.
            #[must_use]
            pub const fn discovery_complete(&self) -> u8 {
                self.discovery_complete
            }

            /// Return the discovered attributes.
            #[must_use]
            pub fn attributes(&self) -> &[AttributeInformation] {
                &self.attributes
            }
        }
    }
}
