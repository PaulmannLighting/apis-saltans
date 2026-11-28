use chrono::{Datelike, NaiveDate, Weekday};
use le_stream::{FromLeStream, ToLeStream};

pub use self::try_from_naive_date_error::TryFromNaiveDateError;
pub use self::try_into_naive_date_error::TryIntoNaiveDateError;

mod try_from_naive_date_error;
mod try_into_naive_date_error;

const YEAR_OFFSET: u16 = 1900;
const NON_VALUE: u8 = 0xff;
const MONTHS_IN_YEAR: u8 = 12;
const MAX_DAYS_IN_MONTH: u8 = 31;
const DAYS_IN_WEEK: u8 = 7;
const LEAP_YEAR: u16 = 2000;
const MONDAY_1900: NaiveDate =
    NaiveDate::from_ymd_opt(YEAR_OFFSET as i32, 1, 1).expect("1900-01-01 is a Monday");

/// Represents a date with year, month, day of the month, and day of the week.
#[cfg_attr(
    feature = "serde",
    derive(serde::Serialize, serde::Deserialize),
    serde(try_from = "DateFields")
)]
#[derive(Debug, Clone, Copy, Eq, Hash, Ord, PartialEq, PartialOrd, ToLeStream)]
pub struct Date {
    year: u8,
    month: u8,
    day_of_month: u8,
    day_of_week: u8,
}

#[cfg_attr(feature = "serde", derive(serde::Deserialize), serde(rename = "Date"))]
#[derive(FromLeStream)]
struct DateFields {
    year: u8,
    month: u8,
    day_of_month: u8,
    day_of_week: u8,
}

impl Date {
    pub(in crate::types) fn read_reportable_change<I>(bytes: I) -> Option<Self>
    where
        I: Iterator<Item = u8>,
    {
        DateFields::from_le_stream(bytes).map(DateFields::into_value)
    }

    #[cfg(feature = "serde")]
    pub(in crate::types) fn deserialize_reportable_change<'de, D>(
        deserializer: D,
    ) -> Result<Self, D::Error>
    where
        D: serde::Deserializer<'de>,
    {
        serde::Deserialize::deserialize(deserializer).map(DateFields::into_value)
    }

    pub(in crate::types) const fn validate_value(self) -> Result<(), &'static str> {
        if !matches!(self.month, NON_VALUE | 1..=MONTHS_IN_YEAR)
            || !matches!(self.day_of_month, NON_VALUE | 1..=MAX_DAYS_IN_MONTH)
            || !matches!(self.day_of_week, NON_VALUE | 1..=DAYS_IN_WEEK)
        {
            return Err("ZCL date field is out of range");
        }
        if self.month != NON_VALUE && self.day_of_month != NON_VALUE {
            // February 29 is possible when no specific year is known.
            let year = if self.year == NON_VALUE {
                LEAP_YEAR
            } else {
                YEAR_OFFSET + self.year as u16
            };
            let Some(date) =
                NaiveDate::from_ymd_opt(year as i32, self.month as u32, self.day_of_month as u32)
            else {
                return Err("invalid ZCL calendar date");
            };
            if self.year != NON_VALUE && !self.matches_weekday(date) {
                return Err("ZCL weekday does not match the calendar date");
            }
        }
        Ok(())
    }

    const fn matches_weekday(self, date: NaiveDate) -> bool {
        if self.day_of_week == NON_VALUE {
            return true;
        }
        let days_from_monday = date.signed_duration_since(MONDAY_1900).num_days();
        days_from_monday.rem_euclid(DAYS_IN_WEEK as i64) + 1 == self.day_of_week as i64
    }

    /// Return the year.
    #[must_use]
    pub fn year(self) -> Option<u16> {
        if self.year == NON_VALUE {
            None
        } else {
            u16::from(self.year).checked_add(YEAR_OFFSET)
        }
    }

    /// Return the month.
    #[must_use]
    pub const fn month(self) -> Option<u8> {
        if self.month == NON_VALUE {
            None
        } else {
            Some(self.month)
        }
    }

    /// Return the day of the month.
    #[must_use]
    pub const fn day_of_month(self) -> Option<u8> {
        if self.day_of_month == NON_VALUE {
            None
        } else {
            Some(self.day_of_month)
        }
    }

    /// Return the day of the week.
    #[must_use]
    pub const fn day_of_week(self) -> Option<u8> {
        if self.day_of_week == NON_VALUE {
            None
        } else {
            Some(self.day_of_week)
        }
    }

    /// Return the day of the week as a [`Weekday`].
    #[must_use]
    pub const fn weekday(self) -> Option<Weekday> {
        match self.day_of_week {
            1 => Some(Weekday::Mon),
            2 => Some(Weekday::Tue),
            3 => Some(Weekday::Wed),
            4 => Some(Weekday::Thu),
            5 => Some(Weekday::Fri),
            6 => Some(Weekday::Sat),
            7 => Some(Weekday::Sun),
            _ => None,
        }
    }

    /// Convert to an `Option<Date>`, returning `None` if all fields are non-values.
    #[must_use]
    pub const fn into_option(self) -> Option<Self> {
        if self.year == NON_VALUE
            && self.month == NON_VALUE
            && self.day_of_month == NON_VALUE
            && self.day_of_week == NON_VALUE
        {
            None
        } else {
            Some(self)
        }
    }
}

impl DateFields {
    const fn into_value(self) -> Date {
        Date {
            year: self.year,
            month: self.month,
            day_of_month: self.day_of_month,
            day_of_week: self.day_of_week,
        }
    }
}

impl TryFrom<DateFields> for Date {
    type Error = &'static str;

    fn try_from(fields: DateFields) -> Result<Self, Self::Error> {
        let value = fields.into_value();
        value.validate_value()?;
        Ok(value)
    }
}

impl FromLeStream for Date {
    fn from_le_stream<I>(bytes: I) -> Option<Self>
    where
        I: Iterator<Item = u8>,
    {
        Self::try_from(DateFields::from_le_stream(bytes)?).ok()
    }
}

impl TryFrom<Date> for NaiveDate {
    type Error = TryIntoNaiveDateError;

    fn try_from(value: Date) -> Result<Self, Self::Error> {
        let Some(year) = value.year() else {
            return Err(TryIntoNaiveDateError::NoYear);
        };

        let Some(month) = value.month() else {
            return Err(TryIntoNaiveDateError::NoMonth);
        };

        let Some(day_of_month) = value.day_of_month() else {
            return Err(TryIntoNaiveDateError::NoDayOfMonth);
        };

        Self::from_ymd_opt(year.into(), month.into(), day_of_month.into())
            .filter(|&date| value.matches_weekday(date))
            .ok_or(TryIntoNaiveDateError::InvalidDate {
                year,
                month,
                day_of_month,
            })
    }
}

impl TryFrom<NaiveDate> for Date {
    type Error = TryFromNaiveDateError;

    #[expect(clippy::unwrap_in_result)]
    fn try_from(value: NaiveDate) -> Result<Self, Self::Error> {
        let Some(year) = value.year().checked_sub(i32::from(YEAR_OFFSET)) else {
            return Err(TryFromNaiveDateError::YearOverflow(value.year()));
        };

        let Ok(year) = year.try_into() else {
            return Err(TryFromNaiveDateError::YearOverflow(value.year()));
        };

        if year == NON_VALUE {
            return Err(TryFromNaiveDateError::YearOffsetIsNonValue);
        }

        // NaiveDate guarantees valid month, day, and weekday values.
        // Furthermore, neither of those values can be 0xff, i.e. the non-value.
        let month = value
            .month()
            .try_into()
            .expect("NaiveDate guarantees a valid month.");
        let day_of_month = value
            .day()
            .try_into()
            .expect("NaiveDate guarantees a valid day.");
        let day_of_week = value
            .weekday()
            .number_from_monday()
            .try_into()
            .expect("NaiveDate guarantees a valid day of week.");
        Ok(Self {
            year,
            month,
            day_of_month,
            day_of_week,
        })
    }
}

#[cfg(test)]
mod tests {
    use chrono::NaiveDate;

    use super::*;

    #[test]
    fn wire_date_rejects_impossible_fields_and_preserves_partial_dates() {
        const VALID: [[u8; 4]; 4] = [
            [124, 2, 29, 4],
            [0xff, 2, 29, 0xff],
            [124, 0xff, 31, 0xff],
            [0xff; 4],
        ];
        const INVALID: [[u8; 4]; 5] = [
            [124, 13, 1, 1],
            [124, 1, 0, 1],
            [124, 1, 1, 8],
            [123, 2, 29, 3],
            [0xff, 4, 31, 0xff],
        ];
        for wire in VALID {
            let date = Date::from_le_stream_exact(wire.into_iter()).unwrap();
            assert!(date.to_le_stream().eq(wire));
        }
        for wire in INVALID {
            assert!(Date::from_le_stream_exact(wire.into_iter()).is_err());
        }
    }

    #[test]
    fn complete_dates_require_consistent_weekdays() {
        use crate::TypeId;
        use crate::types::Type;

        const THURSDAY: u8 = 4;
        const FRIDAY: u8 = 5;
        const VALID: [[u8; 4]; 4] = [
            [124, 2, 29, THURSDAY],
            [124, 2, 29, NON_VALUE],
            [NON_VALUE, 2, 29, FRIDAY],
            [124, 2, NON_VALUE, FRIDAY],
        ];
        const CONTRADICTORY: [u8; 4] = [124, 2, 29, FRIDAY];
        for wire in VALID {
            let date = Date::from_le_stream_exact(wire.into_iter()).unwrap();
            assert!(date.to_le_stream().eq(wire));
        }
        assert!(Date::from_le_stream_exact(CONTRADICTORY.into_iter()).is_err());

        let threshold = Type::read_reportable_change(Date::ID, CONTRADICTORY.into_iter()).unwrap();
        assert!(!threshold.is_valid_attribute_value());
        let Type::Date(date) = threshold else {
            panic!("expected a Date threshold");
        };
        assert!(date.to_le_stream().eq(CONTRADICTORY));
        assert!(NaiveDate::try_from(date).is_err());
    }

    #[cfg(feature = "serde")]
    #[test]
    fn serde_date_validates_its_existing_fields() {
        use serde::Deserialize;
        use serde::de::value::{Error, MapDeserializer};

        const PARTIAL: [(&str, u8); 4] = [
            ("year", 0xff),
            ("month", 2),
            ("day_of_month", 29),
            ("day_of_week", 0xff),
        ];
        const COMPLETE: [(&str, u8); 4] = [
            ("year", 124),
            ("month", 2),
            ("day_of_month", 29),
            ("day_of_week", 4),
        ];
        let date =
            Date::deserialize(MapDeserializer::<_, Error>::new(PARTIAL.into_iter())).unwrap();
        assert!(date.to_le_stream().eq([0xff, 2, 29, 0xff]));
        let invalid =
            PARTIAL.map(|(field, value)| (field, if field == "month" { 13 } else { value }));
        assert!(Date::deserialize(MapDeserializer::<_, Error>::new(invalid.into_iter())).is_err());

        let date =
            Date::deserialize(MapDeserializer::<_, Error>::new(COMPLETE.into_iter())).unwrap();
        assert_eq!(date.weekday(), Some(Weekday::Thu));
        let contradictory =
            COMPLETE.map(|(field, value)| (field, if field == "day_of_week" { 5 } else { value }));
        assert!(
            Date::deserialize(MapDeserializer::<_, Error>::new(contradictory.into_iter())).is_err()
        );
    }

    #[test]
    fn into_naive_date() {
        let date = Date {
            year: (2023 - YEAR_OFFSET).try_into().expect("Year is valid."),
            month: 3,
            day_of_month: 14,
            day_of_week: 2,
        };
        let naive_date: NaiveDate = date.try_into().unwrap();
        assert_eq!(naive_date, NaiveDate::from_ymd_opt(2023, 3, 14).unwrap());
    }

    #[test]
    fn into_naive_date_no_year() {
        let date = Date {
            year: 0xff,
            month: 3,
            day_of_month: 14,
            day_of_week: 2,
        };
        let result = NaiveDate::try_from(date);
        assert_eq!(result, Err(TryIntoNaiveDateError::NoYear));
    }

    #[test]
    fn into_naive_date_no_month() {
        let date = Date {
            year: (2023 - YEAR_OFFSET).try_into().expect("Year is valid."),
            month: 0xff,
            day_of_month: 14,
            day_of_week: 2,
        };
        let result = NaiveDate::try_from(date);
        assert_eq!(result, Err(TryIntoNaiveDateError::NoMonth));
    }

    #[test]
    fn into_naive_date_no_day_of_month() {
        let date = Date {
            year: (2023 - YEAR_OFFSET).try_into().expect("Year is valid."),
            month: 3,
            day_of_month: 0xff,
            day_of_week: 2,
        };
        let result = NaiveDate::try_from(date);
        assert_eq!(result, Err(TryIntoNaiveDateError::NoDayOfMonth));
    }

    #[test]
    fn into_naive_date_invalid_month() {
        let date = Date {
            year: (2023 - YEAR_OFFSET).try_into().expect("Year is valid."),
            month: 13,
            day_of_month: 14,
            day_of_week: 2,
        };
        let result = NaiveDate::try_from(date);
        assert_eq!(
            result,
            Err(TryIntoNaiveDateError::InvalidDate {
                year: 2023,
                month: 13,
                day_of_month: 14,
            })
        );
    }

    #[test]
    fn into_naive_date_invalid_day_of_month() {
        let date = Date {
            year: (2023 - YEAR_OFFSET).try_into().expect("Year is valid."),
            month: 3,
            day_of_month: 32,
            day_of_week: 2,
        };
        let result = NaiveDate::try_from(date);
        assert_eq!(
            result,
            Err(TryIntoNaiveDateError::InvalidDate {
                year: 2023,
                month: 3,
                day_of_month: 32,
            })
        );
    }

    #[test]
    fn try_from_naive_date() {
        let naive_date = NaiveDate::from_ymd_opt(2023, 3, 14).unwrap();
        let date = Date::try_from(naive_date).unwrap();
        assert_eq!(date.year(), Some(2023));
        assert_eq!(date.month(), Some(3));
        assert_eq!(date.day_of_month(), Some(14));
        assert_eq!(date.day_of_week(), Some(2));
        assert_eq!(date.weekday(), Some(Weekday::Tue));
    }

    #[test]
    fn try_from_naive_date_year_overflow() {
        let naive_date = NaiveDate::from_ymd_opt(2156, 3, 14).unwrap();
        let result = Date::try_from(naive_date);
        assert_eq!(result, Err(TryFromNaiveDateError::YearOverflow(2156)));
    }

    #[test]
    fn try_from_naive_date_year_no_value() {
        let naive_date = NaiveDate::from_ymd_opt(2155, 3, 14).unwrap();
        let result = Date::try_from(naive_date);
        assert_eq!(result, Err(TryFromNaiveDateError::YearOffsetIsNonValue));
    }
}
