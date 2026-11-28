use core::iter::{Chain, Once, once};

use le_stream::{FromLeStream, ToLeStream};
use zb_core::{Cluster, Direction};

use crate::Status;
use crate::macros::zcl_command;

type PayloadBytes = Chain<Once<u8>, <Option<AlarmDetails> as ToLeStream>::Iter>;

/// Details of the earliest entry in the alarm log.
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[derive(Clone, Copy, Debug, Eq, Hash, Ord, PartialEq, PartialOrd, FromLeStream, ToLeStream)]
pub struct AlarmDetails {
    /// Alarm code from the entry.
    pub alarm_code: u8,
    /// Cluster that generated the alarm.
    pub cluster_id: u16,
    /// Timestamp from the Time cluster, or `u32::MAX` when unavailable.
    pub timestamp: u32,
}

zcl_command! {
    /// Response to a [`GetAlarm`](super::GetAlarm) command.
    GetAlarmResponse {
        { Cluster::Alarms } => Alarms;
        command_id: 0x01;
        direction: Direction::ServerToClient;
        disable_default_response: true;
        derive(Copy);
        fields {
            details: Option<AlarmDetails>,
        }

        constructor {
            /// Creates a response containing the earliest entry.
            #[must_use]
            pub const fn found(details: AlarmDetails) -> Self {
                Self { details: Some(details) }
            }

            /// Creates a response for an empty alarm log.
            #[must_use]
            pub const fn not_found() -> Self {
                Self { details: None }
            }
        }

        getters {
            /// Returns the status of the Get Alarm command.
            #[must_use]
            pub const fn status(self) -> u8 {
                if self.details.is_some() { Status::Success as u8 } else { Status::NotFound as u8 }
            }

            /// Returns the earliest entry, if the alarm log contains one.
            #[must_use]
            pub const fn details(self) -> Option<AlarmDetails> {
                self.details
            }
        }

        from_le_stream {
            fn from_le_stream<I>(mut bytes: I) -> Option<Self>
            where
                I: Iterator<Item = u8>,
            {
                match Status::try_from(u8::from_le_stream(&mut bytes)?).ok()? {
                    Status::Success => Some(Self::found(AlarmDetails::from_le_stream(bytes)?)),
                    Status::NotFound => Some(Self::not_found()),
                    _ => None,
                }
            }
        }

        to_le_stream {
            type Iter = PayloadBytes;

            fn to_le_stream(self) -> Self::Iter {
                once(self.status()).chain(self.details.to_le_stream())
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use alloc::vec::Vec;

    use le_stream::{FromLeStream, ToLeStream};

    use super::GetAlarmResponse;
    use crate::{Cluster, Frame, alarms};

    #[test]
    fn dispatches_empty_alarm_log_and_preserves_success_details() {
        let frame = Frame::parse(0x0009, [0x09, 0x42, 0x01, 0x8b].into_iter()).unwrap();
        let Cluster::Alarms(alarms::Command::GetAlarmResponse(empty)) = frame.into_payload() else {
            panic!("expected Get Alarm Response");
        };
        assert_eq!(empty.details(), None);
        assert_eq!(empty.to_le_stream().collect::<Vec<_>>(), [0x8b]);

        let wire = [0x00, 0x05, 0x06, 0x00, 0xff, 0xff, 0xff, 0xff];
        let found = GetAlarmResponse::from_le_stream(wire.into_iter()).unwrap();
        assert_eq!(found.details().unwrap().timestamp, u32::MAX);
        assert_eq!(found.to_le_stream().collect::<Vec<_>>(), wire);
        assert!(GetAlarmResponse::from_le_stream([0x00].into_iter()).is_none());
    }
}
