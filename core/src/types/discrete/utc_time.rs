use jiff::{SignedDuration, Timestamp};
use le_stream::{FromLeStream, ToLeStream};

const ZIGBEE_EPOCH_UNIX_SECONDS: i64 = 946_684_800;
const ZIGBEE_EPOCH: Timestamp = Timestamp::constant(ZIGBEE_EPOCH_UNIX_SECONDS, 0);
const NON_VALUE: u32 = u32::MAX;

/// Whole seconds since 2000-01-01 00:00:00 UTC, or the Zigbee non-value.
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[derive(Clone, Copy, Debug, Eq, Hash, Ord, PartialEq, PartialOrd, FromLeStream, ToLeStream)]
pub struct UtcTime(u32);

impl From<UtcTime> for Option<u32> {
    fn from(value: UtcTime) -> Self {
        if value.0 == NON_VALUE {
            None
        } else {
            Some(value.0)
        }
    }
}

impl TryFrom<SignedDuration> for UtcTime {
    type Error = i64;

    /// Converts the elapsed duration from the Zigbee epoch, truncating toward zero.
    ///
    /// # Errors
    ///
    /// Returns the whole seconds if they are negative, reserved, or out of range.
    fn try_from(value: SignedDuration) -> Result<Self, Self::Error> {
        let whole_seconds = value.as_secs();
        let seconds = u32::try_from(whole_seconds).map_err(|_| whole_seconds)?;
        if seconds == NON_VALUE {
            return Err(whole_seconds);
        }
        Ok(Self(seconds))
    }
}

impl TryFrom<Timestamp> for UtcTime {
    type Error = i64;

    /// Converts a timestamp to whole seconds since the Zigbee epoch, truncating toward zero.
    ///
    /// # Errors
    ///
    /// Returns the whole seconds since the epoch if they are negative, reserved, or out of range.
    fn try_from(value: Timestamp) -> Result<Self, Self::Error> {
        Self::try_from(value.duration_since(ZIGBEE_EPOCH))
    }
}

impl TryFrom<UtcTime> for SignedDuration {
    type Error = ();

    fn try_from(value: UtcTime) -> Result<Self, Self::Error> {
        Option::<u32>::from(value)
            .map(|seconds| Self::from_secs(i64::from(seconds)))
            .ok_or(())
    }
}

impl TryFrom<UtcTime> for Timestamp {
    type Error = ();

    fn try_from(value: UtcTime) -> Result<Self, Self::Error> {
        let seconds = Option::<u32>::from(value).ok_or(())?;
        Self::from_second(ZIGBEE_EPOCH_UNIX_SECONDS + i64::from(seconds)).map_err(|_| ())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn wire_utc_time_round_trips_seconds_and_non_value() {
        for (wire, expected) in [
            ([0x78, 0x56, 0x34, 0x12], Some(0x1234_5678)),
            ([0xff; 4], None),
        ] {
            let time = UtcTime::from_le_stream_exact(wire.into_iter()).unwrap();
            assert_eq!(Option::<u32>::from(time), expected);
            assert!(time.to_le_stream().eq(wire));
        }
    }

    #[test]
    fn timestamps_round_trip_the_zigbee_range() {
        let epoch: Timestamp = "2000-01-01T00:00:00Z".parse().unwrap();
        assert_eq!(Timestamp::try_from(UtcTime(0)), Ok(epoch));
        for seconds in [0, 1000, NON_VALUE - 1] {
            let duration = SignedDuration::from_secs(i64::from(seconds));
            let timestamp = epoch.checked_add(duration).unwrap();
            assert_eq!(Timestamp::try_from(UtcTime(seconds)), Ok(timestamp));
            assert_eq!(UtcTime::try_from(timestamp), Ok(UtcTime(seconds)));
            assert_eq!(SignedDuration::try_from(UtcTime(seconds)), Ok(duration));
        }
        assert_eq!(Timestamp::try_from(UtcTime(NON_VALUE)), Err(()));
        assert_eq!(SignedDuration::try_from(UtcTime(NON_VALUE)), Err(()));
    }

    #[test]
    fn utc_time_checks_its_range_after_truncating_toward_zero() {
        const HALF_SECOND: i32 = 500_000_000;
        for (duration, expected) in [
            (SignedDuration::new(1, HALF_SECOND), Ok(UtcTime(1))),
            (SignedDuration::new(0, -HALF_SECOND), Ok(UtcTime(0))),
            (SignedDuration::new(-1, -HALF_SECOND), Err(-1)),
            (
                SignedDuration::from_secs(i64::from(NON_VALUE)),
                Err(i64::from(NON_VALUE)),
            ),
            (
                SignedDuration::from_secs(i64::from(NON_VALUE) + 1),
                Err(i64::from(NON_VALUE) + 1),
            ),
        ] {
            let timestamp = ZIGBEE_EPOCH.checked_add(duration).unwrap();
            assert_eq!(UtcTime::try_from(duration), expected);
            assert_eq!(UtcTime::try_from(timestamp), expected);
        }
    }
}
