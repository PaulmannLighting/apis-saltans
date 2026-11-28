use core::fmt::{Display, Formatter, Write};
use core::str::{FromStr, Utf8Error};

use chrono::{Datelike, NaiveDate};
use either::{Either, Left, Right};
use zb_core::TypeId;
use zb_core::types::{String, Type};

pub use self::parse_error::ParseError;
use crate::{Discrete, ReportingType};

mod parse_error;

const DATE_FORMAT: &str = "%Y%m%d";
const DATE_LENGTH: usize = 8;
const MAX_CUSTOM_SIZE: usize = 8;
const MAX_YEAR: i32 = 9999;

/// Manufacturer-defined suffix containing up to eight bytes.
pub type CustomString = heapless::String<MAX_CUSTOM_SIZE>;

/// A Basic cluster `DateCode` value.
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[derive(Clone, Debug, Default, Eq, Hash, Ord, PartialEq, PartialOrd)]
pub enum DateCode {
    /// The default, zero-length string.
    #[default]
    Empty,

    /// An unavailable value, represented by the ZCL string non-value.
    NonValue,

    /// A manufacture date and its optional manufacturer-defined suffix.
    Dated(ManufactureDateCode),
}

/// The nonempty form of a `DateCode`, with a four-digit year.
#[cfg_attr(
    feature = "serde",
    derive(serde::Serialize, serde::Deserialize),
    serde(try_from = "DateCodeFields")
)]
#[derive(Clone, Debug, Eq, Hash, Ord, PartialEq, PartialOrd)]
pub struct ManufactureDateCode {
    date: NaiveDate,
    custom: CustomString,
}

#[cfg(feature = "serde")]
#[derive(serde::Deserialize)]
struct DateCodeFields {
    date: NaiveDate,
    custom: CustomString,
}

impl ManufactureDateCode {
    fn new(date: NaiveDate, custom: CustomString) -> Result<Self, ParseError> {
        if (0..=MAX_YEAR).contains(&date.year()) {
            Ok(Self { date, custom })
        } else {
            Err(ParseError::InvalidFormat)
        }
    }
}

#[cfg(feature = "serde")]
impl TryFrom<DateCodeFields> for ManufactureDateCode {
    type Error = ParseError;

    fn try_from(fields: DateCodeFields) -> Result<Self, Self::Error> {
        Self::new(fields.date, fields.custom)
    }
}

impl TypeId for DateCode {
    const ID: u8 = <String as TypeId>::ID;
}

impl DateCode {
    /// Create a `DateCode` for a calendar date with a four-digit year.
    /// # Errors
    /// Returns an error when the year cannot be represented as four digits.
    pub fn new(date: NaiveDate, custom: CustomString) -> Result<Self, ParseError> {
        ManufactureDateCode::new(date, custom).map(Self::Dated)
    }

    /// Returns the manufacture date if present.
    #[must_use]
    pub const fn date(&self) -> Option<NaiveDate> {
        match self {
            Self::Dated(value) => Some(value.date),
            Self::Empty | Self::NonValue => None,
        }
    }

    /// Returns the manufacturer's suffix, or an empty string if absent.
    #[must_use]
    pub fn custom(&self) -> &str {
        match self {
            Self::Dated(value) => &value.custom,
            Self::Empty | Self::NonValue => "",
        }
    }
}

impl Display for DateCode {
    fn fmt(&self, f: &mut Formatter<'_>) -> core::fmt::Result {
        if let Self::Dated(value) = self {
            let date = value.date;
            write!(
                f,
                "{:04}{:02}{:02}{}",
                date.year(),
                date.month(),
                date.day(),
                value.custom
            )?;
        }
        Ok(())
    }
}

impl From<DateCode> for String<16> {
    fn from(date_code: DateCode) -> Self {
        Self::from(&date_code)
    }
}

impl From<&DateCode> for String<16> {
    fn from(date_code: &DateCode) -> Self {
        if matches!(date_code, DateCode::NonValue) {
            return Self::NON_VALUE;
        }
        let mut buffer = heapless::String::new();
        write!(buffer, "{date_code}").expect("date and custom suffix fit");
        Self::from(buffer)
    }
}

impl From<DateCode> for Type {
    fn from(date_code: DateCode) -> Self {
        String::<16>::from(date_code).into()
    }
}

impl FromStr for DateCode {
    type Err = ParseError;

    fn from_str(text: &str) -> Result<Self, Self::Err> {
        if text.is_empty() {
            return Ok(Self::Empty);
        }
        let (prefix, suffix) = text
            .split_at_checked(DATE_LENGTH)
            .ok_or(ParseError::InvalidFormat)?;
        if !prefix.bytes().all(|byte| byte.is_ascii_digit()) {
            return Err(ParseError::InvalidFormat);
        }
        let date = NaiveDate::parse_from_str(prefix, DATE_FORMAT)?;
        let mut custom = CustomString::new();
        custom.push_str(suffix)?;
        Self::new(date, custom)
    }
}

impl<const CAPACITY: usize> TryFrom<String<CAPACITY>> for DateCode {
    type Error = Either<Utf8Error, ParseError>;

    fn try_from(value: String<CAPACITY>) -> Result<Self, Self::Error> {
        if value.is_non_value() {
            Ok(Self::NonValue)
        } else {
            Self::from_str(value.try_as_str().map_err(Left)?).map_err(Right)
        }
    }
}

impl TryFrom<Type> for DateCode {
    type Error = Type;

    fn try_from(typ: Type) -> Result<Self, Self::Error> {
        if let Type::String(value) = typ {
            if value.is_non_value() {
                return Ok(Self::NonValue);
            }
            if let Some(date) = value.try_as_str().ok().and_then(|text| text.parse().ok()) {
                return Ok(date);
            }
            Err(Type::String(value))
        } else {
            Err(typ)
        }
    }
}

impl ReportingType for DateCode {
    type Configuration = Discrete<Self>;
}

#[cfg(test)]
mod tests {
    use le_stream::{FromLeStream, ToLeStream};

    use super::*;

    #[test]
    fn empty_and_unavailable_date_codes_round_trip() {
        for (wire, expected) in [
            ([0x42, 0], DateCode::Empty),
            ([0x42, 0xff], DateCode::NonValue),
        ] {
            let value = Type::from_le_stream(wire.into_iter()).unwrap();
            let date = DateCode::try_from(value).unwrap();
            assert_eq!(date, expected);
            assert_eq!(date.date(), None);
            assert!(Type::from(date).to_le_stream().eq(wire));
        }
    }

    #[test]
    fn date_code_requires_eight_date_digits_and_retains_the_suffix() {
        let code: DateCode = "20060814Custom".parse().unwrap();
        assert_eq!(code.date(), NaiveDate::from_ymd_opt(2006, 8, 14));
        assert_eq!(code.custom(), "Custom");
        assert_eq!(
            String::<16>::from(code).try_as_str().unwrap(),
            "20060814Custom"
        );
        assert!("-00010102".parse::<DateCode>().is_err());
        assert!("20060230".parse::<DateCode>().is_err());
        assert!(
            DateCode::new(
                NaiveDate::from_ymd_opt(10_000, 1, 2).unwrap(),
                CustomString::new()
            )
            .is_err()
        );
    }
}
