#[cfg(feature = "serde")]
use core::fmt::{Display, Formatter};
use core::str::FromStr;

use jiff::civil;
#[cfg(feature = "serde")]
use serde::de::{Error, Visitor};
#[cfg(feature = "serde")]
use serde::{Deserialize, Deserializer, Serialize, Serializer};

use super::{InvalidCalendarDate, ParseError};

const MAX_YEAR: u16 = 9999;
const YEAR_WIDTH: usize = 4;
const COMPONENT_WIDTH: usize = 2;

/// A validated Gregorian date with a year in 0..=9999.
#[derive(Clone, Copy, Debug, Eq, Hash, Ord, PartialEq, PartialOrd)]
pub(super) struct ManufactureDate(civil::Date);

impl ManufactureDate {
    pub(super) fn new(year: u16, month: u8, day: u8) -> Result<Self, ParseError> {
        if year > MAX_YEAR {
            return Err(ParseError::InvalidFormat);
        }
        civil::Date::new(year.cast_signed(), month.cast_signed(), day.cast_signed())
            .map(Self)
            .map_err(|_| InvalidCalendarDate { year, month, day }.into())
    }

    pub(super) const fn civil(self) -> civil::Date {
        self.0
    }

    pub(super) fn from_compact(text: &str) -> Result<Self, ParseError> {
        if text.len() != super::DATE_LENGTH {
            return Err(ParseError::InvalidFormat);
        }
        let (year, rest) = text
            .split_at_checked(YEAR_WIDTH)
            .ok_or(ParseError::InvalidFormat)?;
        let (month, day) = rest
            .split_at_checked(COMPONENT_WIDTH)
            .ok_or(ParseError::InvalidFormat)?;
        Self::new(
            parse_decimal(year, YEAR_WIDTH)?,
            parse_decimal(month, COMPONENT_WIDTH)?,
            parse_decimal(day, COMPONENT_WIDTH)?,
        )
    }

    #[cfg(feature = "serde")]
    fn from_serde_date(text: &str) -> Result<Self, ParseError> {
        // Keep accepting the signed and unpadded date strings accepted by the former reader.
        let text = text.trim();
        let unsigned = text.strip_prefix(['+', '-']).unwrap_or(text);
        let (year, rest) = unsigned.split_once('-').ok_or(ParseError::InvalidFormat)?;
        let (month, day) = rest.split_once('-').ok_or(ParseError::InvalidFormat)?;
        let year_width = if unsigned.len() == text.len() {
            YEAR_WIDTH
        } else {
            usize::MAX
        };
        let year = parse_decimal(year.trim_end(), year_width)?;
        if text.starts_with('-') && year != 0 {
            return Err(ParseError::InvalidFormat);
        }
        Self::new(
            year,
            parse_decimal(month.trim(), COMPONENT_WIDTH)?,
            parse_decimal(day.trim_start(), COMPONENT_WIDTH)?,
        )
    }
}

impl TryFrom<civil::Date> for ManufactureDate {
    type Error = ParseError;

    fn try_from(date: civil::Date) -> Result<Self, Self::Error> {
        if date.year() < 0 {
            return Err(ParseError::InvalidFormat);
        }
        Ok(Self(date))
    }
}

fn parse_decimal<T>(text: &str, max_width: usize) -> Result<T, ParseError>
where
    T: FromStr,
{
    if text.len() > max_width || !text.bytes().all(|byte| byte.is_ascii_digit()) {
        return Err(ParseError::InvalidFormat);
    }
    text.parse().map_err(|_| ParseError::InvalidFormat)
}

#[cfg(feature = "serde")]
impl Display for ManufactureDate {
    fn fmt(&self, formatter: &mut Formatter<'_>) -> core::fmt::Result {
        self.0.fmt(formatter)
    }
}

#[cfg(feature = "serde")]
impl Serialize for ManufactureDate {
    fn serialize<S>(&self, serializer: S) -> Result<S::Ok, S::Error>
    where
        S: Serializer,
    {
        serializer.collect_str(self)
    }
}

#[cfg(feature = "serde")]
impl<'de> Deserialize<'de> for ManufactureDate {
    fn deserialize<D>(deserializer: D) -> Result<Self, D::Error>
    where
        D: Deserializer<'de>,
    {
        struct DateVisitor;

        impl Visitor<'_> for DateVisitor {
            type Value = ManufactureDate;

            fn expecting(&self, formatter: &mut Formatter<'_>) -> core::fmt::Result {
                formatter.write_str("a manufacture date string")
            }

            fn visit_str<E>(self, value: &str) -> Result<Self::Value, E>
            where
                E: Error,
            {
                ManufactureDate::from_serde_date(value).map_err(E::custom)
            }
        }

        deserializer.deserialize_str(DateVisitor)
    }
}
