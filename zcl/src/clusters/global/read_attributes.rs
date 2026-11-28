//! Reading Attributes Command and Response.

use zb_core::Direction;

pub use self::read_attributes_status::ReadAttributesStatus;
use crate::macros::zcl_command;
use crate::storage::{AttributeIds, Records};
use crate::{ParseAttributeError, Readable};

mod read_attributes_status;

zcl_command! {
    /// Read Attributes Command.
    Command {
        Global;
        command_id: 0x00;
        direction: Direction::ClientToServer;
        parse_direction: crate::ParseDirection::Both;
        response: Response;
        => crate::global::ReadAttributes;
        non_empty_records {
            attribute_ids: AttributeIds,
        }

        getters {
            /// Returns the attribute IDs of the command.
            #[must_use]
            pub fn attribute_ids(&self) -> &[u16] {
                &self.attribute_ids
            }
        }
    }
}

zcl_command! {
    /// Read Attributes Response.
    Response {
        Global;
        command_id: 0x01;
        direction: Direction::ServerToClient;
        parse_direction: crate::ParseDirection::Both;
        => crate::global::ReadAttributesResponse;
        fields {
            attribute_values: Records<ReadAttributesStatus>,
        }

        getters {
            /// Return every record in wire order, including unknown attribute IDs and failures.
            #[must_use]
            pub fn records(&self) -> &[ReadAttributesStatus] {
                &self.attribute_values
            }
        }

        impl {
            impl Response {
                /// Returns an iterator over the parsed attribute values in the response.
                pub fn parse<T>(
                    self,
                ) -> impl Iterator<Item = Result<T::Attribute, ParseAttributeError<T>>>
                where
                    T: Readable,
                {
                    self.attribute_values.into_iter().map(|status| {
                        let (id, result) = status.into_parts();

                        match result {
                            Ok(typ) => T::try_from(id)
                                .map_err(ParseAttributeError::InvalidId)
                                .and_then(|id| T::Attribute::try_from((id, typ)).map_err(Into::into)),
                            Err(status) => Err(ParseAttributeError::Unsupported {
                                id, status
                            }),
                        }
                    })
                }
            }

            impl<T> From<Response> for Records<Result<T::Attribute, ParseAttributeError<T>>>
            where
                T: Readable,
            {
                fn from(response: Response) -> Self {
                    response.parse::<T>().collect()
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use le_stream::{FromLeStream, ToLeStream};

    use super::Response;
    use crate::Frame;

    const SUCCESS: [u8; 5] = [0, 0, 0, 0x10, 1];
    const FAILURE: [u8; 3] = [0x34, 0x12, 0x86];
    const ON_OFF_CLUSTER: u16 = 0x0006;
    const RESPONSE_HEADER: [u8; 3] = [0x18, 0x42, 0x01];

    #[test]
    fn exposes_typed_records_and_rejects_malformed_tails() {
        let single = Response::from_le_stream(SUCCESS.into_iter()).unwrap();
        assert!(single.records()[0].clone().into_parts().1.is_ok());
        assert!(Response::from_le_stream(SUCCESS.into_iter().chain([0, 0, 0])).is_none());

        let wire = SUCCESS.into_iter().chain(FAILURE);
        let response = Response::from_le_stream(wire.clone()).unwrap();
        let [success, failure] = response.records() else {
            panic!("expected both records");
        };
        let (id, value) = success.clone().into_parts();
        assert_eq!(id, 0);
        assert!(value.is_ok());
        let (id, error) = failure.clone().into_parts();
        assert_eq!(id, 0x1234);
        assert!(error.is_err());
        assert!(Response::from_le_stream(wire.chain([0, 0, 0])).is_none());
    }

    #[test]
    fn frame_parser_rejects_a_malformed_read_response_tail() {
        let wire = RESPONSE_HEADER.into_iter().chain(SUCCESS);
        assert!(Frame::parse(ON_OFF_CLUSTER, wire.clone()).is_ok());
        assert!(Frame::parse(ON_OFF_CLUSTER, wire.chain([0, 0, 0])).is_err());
    }

    #[test]
    fn frame_parser_reads_more_than_255_attribute_statuses() {
        const COUNT: u16 = 256;
        let wire = RESPONSE_HEADER.into_iter().chain((0..COUNT).flat_map(|id| {
            id.to_le_bytes()
                .into_iter()
                .chain(SUCCESS[2..].iter().copied())
        }));
        let (header, payload) = Frame::parse(ON_OFF_CLUSTER, wire.clone())
            .unwrap()
            .into_parts();
        let response = Response::try_from(payload).unwrap();
        assert_eq!(response.records().len(), usize::from(COUNT));
        assert_eq!(
            response.records().last().unwrap().clone().into_parts().0,
            COUNT - 1
        );
        assert!(
            header
                .to_le_stream()
                .chain(response.to_le_stream())
                .eq(wire.clone())
        );
        assert!(Frame::parse(ON_OFF_CLUSTER, wire.chain([0, 0, 0])).is_err());
    }
}
