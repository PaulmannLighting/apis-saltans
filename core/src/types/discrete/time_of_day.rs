use chrono::{NaiveTime, Timelike};
use le_stream::{FromLeStream, ToLeStream};
use log::debug;

pub use self::try_from_naive_time_error::TryFromNaiveTimeError;
pub use self::try_into_naive_time_error::TryIntoNaiveTimeError;

mod try_from_naive_time_error;
mod try_into_naive_time_error;

const NANOS_PER_HUNDREDTHS: u32 = 10_000_000;
const MILLIS_PER_HUNDREDTH: u32 = 10;
const NON_VALUE: u8 = 0xff;
const MAX_HOUR: u8 = 23;
const MAX_MINUTE: u8 = 59;
const MAX_SECOND: u8 = 59;
const MAX_HUNDREDTHS: u8 = 99;

/// Represents a time of day with hour, minute, second, and hundredths of a second.
#[cfg_attr(
    feature = "serde",
    derive(serde::Serialize, serde::Deserialize),
    serde(try_from = "TimeOfDayFields")
)]
#[derive(Clone, Copy, Debug, Default, Eq, Hash, Ord, PartialEq, PartialOrd, ToLeStream)]
pub struct TimeOfDay {
    hour: u8,
    minute: u8,
    second: u8,
    hundredths: u8,
}

#[cfg_attr(
    feature = "serde",
    derive(serde::Deserialize),
    serde(rename = "TimeOfDay")
)]
#[derive(FromLeStream)]
struct TimeOfDayFields {
    hour: u8,
    minute: u8,
    second: u8,
    hundredths: u8,
}

impl TimeOfDay {
    pub(in crate::types) fn read_reportable_change<I>(bytes: I) -> Option<Self>
    where
        I: Iterator<Item = u8>,
    {
        TimeOfDayFields::from_le_stream(bytes).map(TimeOfDayFields::into_value)
    }

    #[cfg(feature = "serde")]
    pub(in crate::types) fn deserialize_reportable_change<'de, D>(
        deserializer: D,
    ) -> Result<Self, D::Error>
    where
        D: serde::Deserializer<'de>,
    {
        serde::Deserialize::deserialize(deserializer).map(TimeOfDayFields::into_value)
    }

    pub(in crate::types) const fn is_valid_value(self) -> bool {
        matches!(self.hour, NON_VALUE | 0..=MAX_HOUR)
            && matches!(self.minute, NON_VALUE | 0..=MAX_MINUTE)
            && matches!(self.second, NON_VALUE | 0..=MAX_SECOND)
            && matches!(self.hundredths, NON_VALUE | 0..=MAX_HUNDREDTHS)
    }

    /// Get the hour of the day.
    #[must_use]
    pub const fn hour(self) -> Option<u8> {
        if self.hour == NON_VALUE {
            None
        } else {
            Some(self.hour)
        }
    }

    /// Get the minute of the hour.
    #[must_use]
    pub const fn minute(self) -> Option<u8> {
        if self.minute == NON_VALUE {
            None
        } else {
            Some(self.minute)
        }
    }

    /// Get the second of the minute.
    #[must_use]
    pub const fn second(self) -> Option<u8> {
        if self.second == NON_VALUE {
            None
        } else {
            Some(self.second)
        }
    }

    /// Get the hundredths of a second.
    #[must_use]
    pub const fn hundredths(self) -> Option<u8> {
        if self.hundredths == NON_VALUE {
            None
        } else {
            Some(self.hundredths)
        }
    }
}

impl TimeOfDayFields {
    const fn into_value(self) -> TimeOfDay {
        TimeOfDay {
            hour: self.hour,
            minute: self.minute,
            second: self.second,
            hundredths: self.hundredths,
        }
    }
}

impl TryFrom<TimeOfDayFields> for TimeOfDay {
    type Error = &'static str;

    fn try_from(fields: TimeOfDayFields) -> Result<Self, Self::Error> {
        let value = fields.into_value();
        if value.is_valid_value() {
            Ok(value)
        } else {
            Err("ZCL time of day field is out of range")
        }
    }
}

impl FromLeStream for TimeOfDay {
    fn from_le_stream<I>(bytes: I) -> Option<Self>
    where
        I: Iterator<Item = u8>,
    {
        Self::try_from(TimeOfDayFields::from_le_stream(bytes)?).ok()
    }
}

impl TryFrom<NaiveTime> for TimeOfDay {
    type Error = TryFromNaiveTimeError;

    fn try_from(value: NaiveTime) -> Result<Self, Self::Error> {
        let Ok(hour) = value.hour().try_into() else {
            return Err(TryFromNaiveTimeError::InvalidHour(value.hour()));
        };

        let Ok(minute) = value.minute().try_into() else {
            return Err(TryFromNaiveTimeError::InvalidMinute(value.minute()));
        };

        let Ok(second) = value.second().try_into() else {
            return Err(TryFromNaiveTimeError::InvalidSecond(value.second()));
        };

        let count = value.nanosecond() / NANOS_PER_HUNDREDTHS;
        let hundredths = u8::try_from(count)
            .ok()
            .filter(|&hundredths| hundredths <= MAX_HUNDREDTHS)
            .ok_or(TryFromNaiveTimeError::InvalidHundredths(count))?;

        let nanos = value.nanosecond() % NANOS_PER_HUNDREDTHS;

        if nanos != 0 {
            debug!("Warning: NaiveTime has non-zero nanoseconds part: {nanos}");
        }

        // NaiveTime guarantees valid ranges of all fields.
        Ok(Self {
            hour,
            minute,
            second,
            hundredths,
        })
    }
}

impl TryFrom<TimeOfDay> for NaiveTime {
    type Error = TryIntoNaiveTimeError;

    /// Converts a complete ZCL time. Unused fields cannot represent a `NaiveTime`.
    ///
    /// # Errors
    /// Returns an error containing the original fields if any field is unused or out of range.
    fn try_from(value: TimeOfDay) -> Result<Self, Self::Error> {
        let TimeOfDay {
            hour,
            minute,
            second,
            hundredths,
        } = value;
        let invalid = || TryIntoNaiveTimeError::new(hour, minute, second, hundredths);
        if hundredths > MAX_HUNDREDTHS {
            return Err(invalid());
        }
        Self::from_hms_milli_opt(
            u32::from(hour),
            u32::from(minute),
            u32::from(second),
            u32::from(hundredths) * MILLIS_PER_HUNDREDTH,
        )
        .ok_or_else(invalid)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn wire_time_rejects_out_of_range_fields_and_keeps_non_values() {
        const VALID: [[u8; 4]; 3] = [[23, 59, 59, 99], [0xff, 59, 0xff, 99], [0xff; 4]];
        const INVALID: [[u8; 4]; 4] = [[24, 0, 0, 0], [0, 60, 0, 0], [0, 0, 60, 0], [0, 0, 0, 100]];
        for wire in VALID {
            let time = TimeOfDay::from_le_stream_exact(wire.into_iter()).unwrap();
            assert!(time.to_le_stream().eq(wire));
        }
        for wire in INVALID {
            assert!(TimeOfDay::from_le_stream_exact(wire.into_iter()).is_err());
        }
    }

    #[cfg(feature = "serde")]
    #[test]
    fn serde_time_validates_its_existing_fields() {
        use serde::Deserialize;
        use serde::de::value::{Error, MapDeserializer};

        const PARTIAL: [(&str, u8); 4] = [
            ("hour", 0xff),
            ("minute", 59),
            ("second", 0xff),
            ("hundredths", 99),
        ];
        let time =
            TimeOfDay::deserialize(MapDeserializer::<_, Error>::new(PARTIAL.into_iter())).unwrap();
        assert!(time.to_le_stream().eq([0xff, 59, 0xff, 99]));
        let invalid =
            PARTIAL.map(|(field, value)| (field, if field == "hour" { 24 } else { value }));
        assert!(
            TimeOfDay::deserialize(MapDeserializer::<_, Error>::new(invalid.into_iter())).is_err()
        );
    }

    #[test]
    fn chrono_leap_second_cannot_produce_an_out_of_range_zcl_time() {
        const NANOS_IN_SECOND: u32 = 1_000_000_000;
        let leap_second = NaiveTime::from_hms_nano_opt(23, 59, 59, NANOS_IN_SECOND).unwrap();
        assert_eq!(
            TimeOfDay::try_from(leap_second),
            Err(TryFromNaiveTimeError::InvalidHundredths(100))
        );
    }

    #[test]
    fn try_into_naive_time() {
        let time_of_day = TimeOfDay {
            hour: 12,
            minute: 34,
            second: 56,
            hundredths: 78,
        };
        let naive_time: NaiveTime = time_of_day.try_into().unwrap();
        assert_eq!(
            naive_time,
            NaiveTime::from_hms_milli_opt(12, 34, 56, 780).unwrap()
        );
    }

    #[test]
    fn chrono_conversion_rejects_unused_fields_without_changing_their_bytes() {
        const PARTIAL: [[u8; 4]; 5] = [
            [NON_VALUE, 34, 56, 78],
            [12, NON_VALUE, 56, 78],
            [12, 34, NON_VALUE, 78],
            [12, 34, 56, NON_VALUE],
            [NON_VALUE; 4],
        ];
        for wire in PARTIAL {
            let value = TimeOfDay::from_le_stream_exact(wire.into_iter()).unwrap();
            assert!(value.to_le_stream().eq(wire));
            let [hour, minute, second, hundredths] = wire;
            assert_eq!(
                NaiveTime::try_from(value),
                Err(TryIntoNaiveTimeError::new(hour, minute, second, hundredths))
            );
        }
        assert_eq!(
            NaiveTime::try_from(TimeOfDay::default()).unwrap(),
            NaiveTime::MIN,
        );
    }

    #[test]
    fn from_naive_time() {
        let naive_time = NaiveTime::from_hms_milli_opt(12, 34, 56, 780).unwrap();
        let time_of_day: TimeOfDay = naive_time.try_into().unwrap();
        assert_eq!(time_of_day.hour(), Some(12));
        assert_eq!(time_of_day.minute(), Some(34));
        assert_eq!(time_of_day.second(), Some(56));
        assert_eq!(time_of_day.hundredths(), Some(78));
    }
}
