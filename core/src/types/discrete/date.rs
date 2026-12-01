use jiff::civil::{self, Weekday};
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

    pub(in crate::types) fn validate_value(self) -> Result<(), &'static str> {
        if !matches!(self.month, NON_VALUE | 1..=MONTHS_IN_YEAR)
            || !matches!(self.day_of_month, NON_VALUE | 1..=MAX_DAYS_IN_MONTH)
            || !matches!(self.day_of_week, NON_VALUE | 1..=DAYS_IN_WEEK)
        {
            return Err("ZCL date field is out of range");
        }
        if self.month != NON_VALUE && self.day_of_month != NON_VALUE {
            // February 29 is possible when no specific year is known.
            let year = self.year();
            let date = civil::Date::new(
                year.unwrap_or(LEAP_YEAR).cast_signed(),
                self.month.cast_signed(),
                self.day_of_month.cast_signed(),
            )
            .map_err(|_| "invalid ZCL calendar date")?;
            if year.is_some() && !self.matches_weekday(date) {
                return Err("ZCL weekday does not match the calendar date");
            }
        }
        Ok(())
    }

    fn matches_weekday(self, date: civil::Date) -> bool {
        self.day_of_week == NON_VALUE
            || self.day_of_week == date.weekday().to_monday_one_offset().cast_unsigned()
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
            1 => Some(Weekday::Monday),
            2 => Some(Weekday::Tuesday),
            3 => Some(Weekday::Wednesday),
            4 => Some(Weekday::Thursday),
            5 => Some(Weekday::Friday),
            6 => Some(Weekday::Saturday),
            7 => Some(Weekday::Sunday),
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

impl TryFrom<Date> for civil::Date {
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

        let invalid = TryIntoNaiveDateError::InvalidDate {
            year,
            month,
            day_of_month,
        };
        let date = Self::new(
            year.cast_signed(),
            month.cast_signed(),
            day_of_month.cast_signed(),
        )
        .map_err(|_| invalid)?;
        if !value.matches_weekday(date) {
            return Err(invalid);
        }
        Ok(date)
    }
}

impl TryFrom<civil::Date> for Date {
    type Error = TryFromNaiveDateError;

    fn try_from(value: civil::Date) -> Result<Self, Self::Error> {
        let civil_year = i32::from(value.year());
        let year = u8::try_from(civil_year - i32::from(YEAR_OFFSET))
            .map_err(|_| TryFromNaiveDateError::YearOverflow(civil_year))?;

        if year == NON_VALUE {
            return Err(TryFromNaiveDateError::YearOffsetIsNonValue);
        }

        Ok(Self {
            year,
            month: value.month().cast_unsigned(),
            day_of_month: value.day().cast_unsigned(),
            day_of_week: value.weekday().to_monday_one_offset().cast_unsigned(),
        })
    }
}

#[cfg(test)]
mod tests {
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
        assert!(civil::Date::try_from(date).is_err());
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
        assert_eq!(date.day_of_week(), Some(4));
        let contradictory =
            COMPLETE.map(|(field, value)| (field, if field == "day_of_week" { 5 } else { value }));
        assert!(
            Date::deserialize(MapDeserializer::<_, Error>::new(contradictory.into_iter())).is_err()
        );
    }

    #[test]
    fn into_civil_date() {
        let date = Date {
            year: (2023 - YEAR_OFFSET).try_into().expect("Year is valid."),
            month: 3,
            day_of_month: 14,
            day_of_week: 2,
        };
        let civil_date: civil::Date = date.try_into().unwrap();
        assert_eq!(civil_date, civil::date(2023, 3, 14));
    }

    #[test]
    fn into_civil_date_no_year() {
        let date = Date {
            year: 0xff,
            month: 3,
            day_of_month: 14,
            day_of_week: 2,
        };
        let result = civil::Date::try_from(date);
        assert_eq!(result, Err(TryIntoNaiveDateError::NoYear));
    }

    #[test]
    fn into_civil_date_no_month() {
        let date = Date {
            year: (2023 - YEAR_OFFSET).try_into().expect("Year is valid."),
            month: 0xff,
            day_of_month: 14,
            day_of_week: 2,
        };
        let result = civil::Date::try_from(date);
        assert_eq!(result, Err(TryIntoNaiveDateError::NoMonth));
    }

    #[test]
    fn into_civil_date_no_day_of_month() {
        let date = Date {
            year: (2023 - YEAR_OFFSET).try_into().expect("Year is valid."),
            month: 3,
            day_of_month: 0xff,
            day_of_week: 2,
        };
        let result = civil::Date::try_from(date);
        assert_eq!(result, Err(TryIntoNaiveDateError::NoDayOfMonth));
    }

    #[test]
    fn into_civil_date_invalid_month() {
        let date = Date {
            year: (2023 - YEAR_OFFSET).try_into().expect("Year is valid."),
            month: 13,
            day_of_month: 14,
            day_of_week: 2,
        };
        let result = civil::Date::try_from(date);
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
    fn into_civil_date_invalid_day_of_month() {
        let date = Date {
            year: (2023 - YEAR_OFFSET).try_into().expect("Year is valid."),
            month: 3,
            day_of_month: 32,
            day_of_week: 2,
        };
        let result = civil::Date::try_from(date);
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
    fn try_from_civil_date() {
        let date = Date::try_from(civil::date(2023, 3, 14)).unwrap();
        assert_eq!(date.year(), Some(2023));
        assert_eq!(date.month(), Some(3));
        assert_eq!(date.day_of_month(), Some(14));
        assert_eq!(date.day_of_week(), Some(2));
        assert_eq!(date.weekday(), Some(Weekday::Tuesday));
    }

    #[test]
    fn try_from_civil_date_year_overflow() {
        let result = Date::try_from(civil::date(2156, 3, 14));
        assert_eq!(result, Err(TryFromNaiveDateError::YearOverflow(2156)));
    }

    #[test]
    fn try_from_civil_date_year_no_value() {
        let result = Date::try_from(civil::date(2155, 3, 14));
        assert_eq!(result, Err(TryFromNaiveDateError::YearOffsetIsNonValue));
    }

    #[test]
    fn wire_calendar_matches_jiff_over_the_zigbee_year_range() {
        for year in 0..NON_VALUE {
            for month in 1..=MONTHS_IN_YEAR {
                for day in 1..=MAX_DAYS_IN_MONTH {
                    let civil_date = civil::Date::new(
                        (YEAR_OFFSET + u16::from(year)).cast_signed(),
                        month.cast_signed(),
                        day.cast_signed(),
                    );
                    let weekday = civil_date.as_ref().map_or(NON_VALUE, |date| {
                        date.weekday().to_monday_one_offset().cast_unsigned()
                    });
                    let wire = [year, month, day, weekday];
                    let zigbee_date = Date::from_le_stream_exact(wire.into_iter());
                    assert_eq!(zigbee_date.is_ok(), civil_date.is_ok(), "{wire:?}");
                    if let Ok(date) = zigbee_date {
                        assert!(date.to_le_stream().eq(wire));
                        assert_eq!(civil::Date::try_from(date).unwrap(), civil_date.unwrap());
                    }
                }
            }
        }
    }
}
