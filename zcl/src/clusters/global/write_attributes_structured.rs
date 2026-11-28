//! Write Attributes Structured Command and Response.

use zb_core::Direction;

pub use self::record::Record;
pub use self::status::Status;
use crate::macros::zcl_command;
use crate::storage::Records;

mod record;
mod status;

zcl_command! {
    /// Write Attributes Structured Command.
    Command {
        Global;
        command_id: 0x0f;
        direction: Direction::ClientToServer;
        parse_direction: crate::ParseDirection::Both;
        response: Response;
        => crate::global::WriteAttributesStructured;
        fields {
            records: Records<Record>,
        }

        getters {
            /// Return the structured write attribute records.
            #[must_use]
            pub fn records(&self) -> &[Record] {
                &self.records
            }
        }
    }
}

zcl_command! {
    /// Write Attributes Structured Response Command.
    #[cfg_attr(feature = "serde", serde(try_from = "ResponseFields"))]
    Response {
        Global;
        command_id: 0x10;
        direction: Direction::ServerToClient;
        parse_direction: crate::ParseDirection::Both;
        => crate::global::WriteAttributesStructuredResponse;
        fields {
            records: Records<Status>,
        }

        constructor {
            /// Creates a response with one success record or one or more complete failures.
            #[must_use]
            pub fn new(records: Records<Status>) -> Option<Self> {
                let first = records.first()?;
                let success = crate::Status::Success as u8;
                if first.status() == success {
                    return (records.len() == 1).then_some(Self { records });
                }
                records.iter().all(|record| record.status() != success).then_some(Self { records })
            }
        }

        getters {
            /// Return the structured write status records.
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
                Self::new(Records::from_le_stream(bytes)?)
            }
        }
    }
}

#[cfg(feature = "serde")]
#[derive(serde::Deserialize)]
struct ResponseFields {
    records: Records<Status>,
}

#[cfg(feature = "serde")]
impl TryFrom<ResponseFields> for Response {
    type Error = &'static str;

    fn try_from(fields: ResponseFields) -> Result<Self, Self::Error> {
        Self::new(fields.records).ok_or("invalid Write Attributes Structured response")
    }
}

#[cfg(test)]
mod tests {
    use le_stream::{FromLeStream, ToLeStream};

    use super::{Response, Status};

    #[test]
    fn structured_write_response_requires_complete_failure_records() {
        const FAILURE: [u8; 6] = [0x86, 0x34, 0x12, 1, 2, 0];
        let success = Response::from_le_stream([0].into_iter()).unwrap();
        assert!(success.to_le_stream().eq([0]));
        let failure = Response::from_le_stream(FAILURE.into_iter()).unwrap();
        assert_eq!(failure.records()[0].selector().unwrap().indexes(), [2]);
        assert!(failure.to_le_stream().eq(FAILURE));
        for length in 0..FAILURE.len() {
            assert!(Response::from_le_stream(FAILURE[..length].iter().copied()).is_none());
        }
        assert!(Response::from_le_stream(core::iter::once(0).chain(FAILURE)).is_none());
        assert!(Response::from_le_stream(FAILURE.into_iter().chain([0])).is_none());
        assert!(Status::new(0x86, Some(0x1234), None).is_none());
    }

    #[test]
    fn structured_write_response_round_trips_more_than_255_failures() {
        const COUNT: u16 = 256;
        const UNSUPPORTED_ATTRIBUTE: u8 = 0x86;
        const WHOLE_ATTRIBUTE: u8 = 0;

        let records = (0..COUNT).map(|id| {
            let wire = [UNSUPPORTED_ATTRIBUTE]
                .into_iter()
                .chain(id.to_le_bytes())
                .chain([WHOLE_ATTRIBUTE]);
            Status::from_le_stream_exact(wire).unwrap()
        });
        let response = Response::new(records.collect()).unwrap();
        assert_eq!(response.records().len(), usize::from(COUNT));
        assert_eq!(
            Response::from_le_stream_exact(response.clone().to_le_stream()),
            Ok(response.clone())
        );
        assert!(
            Response::from_le_stream_exact(response.to_le_stream().chain([UNSUPPORTED_ATTRIBUTE]))
                .is_err()
        );
    }
}
