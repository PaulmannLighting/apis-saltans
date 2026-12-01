use core::fmt::{Display, Formatter, Write};
use core::str::{FromStr, Utf8Error};

use either::{Either, Left, Right};
use jiff::civil;
#[cfg(feature = "serde")]
use serde::de::{self, MapAccess, Visitor};
#[cfg(feature = "serde")]
use serde::{Deserialize, Deserializer};
use zb_core::TypeId;
use zb_core::types::{String, Type};

use self::manufacture_date::ManufactureDate;
pub use self::parse_error::{InvalidCalendarDate, ParseError};
use crate::{Discrete, ReportingType};

mod manufacture_date;
mod parse_error;

const DATE_LENGTH: usize = 8;
const MAX_CUSTOM_SIZE: usize = 8;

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
    serde(rename(deserialize = "DateCodeFields"))
)]
#[derive(Clone, Debug, Eq, Hash, Ord, PartialEq, PartialOrd)]
pub struct ManufactureDateCode {
    date: ManufactureDate,
    custom: CustomString,
}

#[cfg(feature = "serde")]
#[derive(Deserialize)]
struct ReadableDateCode {
    date: Option<ManufactureDate>,
    custom: Option<CustomString>,
    #[serde(rename = "Dated")]
    dated: Option<ManufactureDateCode>,
}

#[cfg(feature = "serde")]
struct DateCodeVisitor;

#[cfg(feature = "serde")]
impl<'de> Visitor<'de> for DateCodeVisitor {
    type Value = DateCode;

    fn expecting(&self, formatter: &mut Formatter<'_>) -> core::fmt::Result {
        formatter.write_str("a manufacture date or a DateCode variant")
    }

    fn visit_str<E>(self, value: &str) -> Result<Self::Value, E>
    where
        E: de::Error,
    {
        match value {
            "Empty" => Ok(DateCode::Empty),
            "NonValue" => Ok(DateCode::NonValue),
            _ => Err(E::unknown_variant(value, &["Empty", "NonValue"])),
        }
    }

    fn visit_map<M>(self, map: M) -> Result<Self::Value, M::Error>
    where
        M: MapAccess<'de>,
    {
        let fields = ReadableDateCode::deserialize(de::value::MapAccessDeserializer::new(map))?;
        match (fields.date, fields.custom, fields.dated) {
            (Some(date), Some(custom), None) => {
                Ok(DateCode::Dated(ManufactureDateCode { date, custom }))
            }
            (None, None, Some(dated)) => Ok(DateCode::Dated(dated)),
            _ => Err(de::Error::custom("invalid manufacture date code")),
        }
    }
}

impl TypeId for DateCode {
    const ID: u8 = <String as TypeId>::ID;
}

impl DateCode {
    /// Reads a flat or tagged date code from a self-describing format such as JSON.
    ///
    /// # Errors
    /// Returns a deserialization error if the date or its representation is invalid.
    #[cfg(feature = "serde")]
    pub fn deserialize_compatible<'de, D>(deserializer: D) -> Result<Self, D::Error>
    where
        D: Deserializer<'de>,
    {
        deserializer.deserialize_any(DateCodeVisitor)
    }

    /// Creates a manufacture date code from Gregorian calendar fields and a suffix.
    ///
    /// # Errors
    /// Returns an error if the year exceeds 9999 or the calendar date is invalid.
    pub fn from_ymd(
        year: u16,
        month: u8,
        day: u8,
        custom: CustomString,
    ) -> Result<Self, ParseError> {
        let date = ManufactureDate::new(year, month, day)?;
        Ok(Self::Dated(ManufactureDateCode { date, custom }))
    }

    /// Returns the manufacture date as `(year, month, day)` if present.
    #[must_use]
    pub fn date_components(&self) -> Option<(u16, u8, u8)> {
        self.date().map(|date| {
            (
                date.year().cast_unsigned(),
                date.month().cast_unsigned(),
                date.day().cast_unsigned(),
            )
        })
    }

    /// Creates a manufacture date code from a Jiff civil date and a suffix.
    ///
    /// # Errors
    /// Returns an error for a negative year.
    pub fn new(date: civil::Date, custom: CustomString) -> Result<Self, ParseError> {
        let date = ManufactureDate::try_from(date)?;
        Ok(Self::Dated(ManufactureDateCode { date, custom }))
    }

    /// Returns the manufacture date as a Jiff civil date if present.
    #[must_use]
    pub const fn date(&self) -> Option<civil::Date> {
        match self {
            Self::Dated(value) => Some(value.date.civil()),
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
            let date = value.date.civil();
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
        let date = ManufactureDate::from_compact(prefix)?;
        let mut custom = CustomString::new();
        custom.push_str(suffix)?;
        Ok(Self::Dated(ManufactureDateCode { date, custom }))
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
            assert_eq!(date.date_components(), None);
            assert_eq!(date.date(), None);
            assert!(Type::from(date).to_le_stream().eq(wire));
        }
    }

    #[cfg(feature = "serde")]
    #[test]
    fn dated_codes_write_tagged_json_and_read_legacy_json_explicitly() {
        const DATED: &str = r#"{"date":"2006-08-14","custom":"Custom"}"#;
        const TAGGED: &str = r#"{"Dated":{"date":"2006-08-14","custom":"Custom"}}"#;
        let date = DateCode::deserialize_compatible(&mut serde_json::Deserializer::from_str(DATED))
            .unwrap();
        assert_eq!(date.date_components(), Some((2006, 8, 14)));
        assert_eq!(serde_json::from_str::<DateCode>(TAGGED).unwrap(), date);
        assert_eq!(serde_json::to_string(&date).unwrap(), TAGGED);
        assert_eq!(
            DateCode::deserialize_compatible(&mut serde_json::Deserializer::from_str(TAGGED))
                .unwrap(),
            date
        );
        for (json, value) in [
            (r#""Empty""#, DateCode::Empty),
            (r#""NonValue""#, DateCode::NonValue),
        ] {
            assert_eq!(serde_json::from_str::<DateCode>(json).unwrap(), value);
            assert_eq!(serde_json::to_string(&value).unwrap(), json);
        }
    }

    #[cfg(feature = "serde")]
    #[test]
    fn date_code_json_preserves_accepted_legacy_date_strings() {
        const LEGACY: &str = r#"{"date":" +02000 - 2 - 9 ","custom":""}"#;
        const PADDED: &str = r#"{"Dated":{"date":"2000 -02 -09","custom":""}}"#;
        const TAGGED: &str = r#"{"Dated":{"date":"2000-02-09","custom":""}}"#;
        let expected = serde_json::from_str::<DateCode>(TAGGED).unwrap();
        let date =
            DateCode::deserialize_compatible(&mut serde_json::Deserializer::from_str(LEGACY))
                .unwrap();
        assert_eq!(date, expected);
        assert_eq!(serde_json::to_string(&date).unwrap(), TAGGED);
        assert_eq!(serde_json::from_str::<DateCode>(PADDED).unwrap(), expected);
        for invalid in ["+10000-02-09", "1900-02-29", "2000-02-09T00:00:00"] {
            let legacy = LEGACY.replace(" +02000 - 2 - 9 ", invalid);
            let tagged = TAGGED.replace("2000-02-09", invalid);
            assert!(
                DateCode::deserialize_compatible(&mut serde_json::Deserializer::from_str(&legacy))
                    .is_err()
            );
            assert!(serde_json::from_str::<DateCode>(&tagged).is_err());
        }
    }

    #[test]
    fn date_code_requires_eight_date_digits_and_retains_the_suffix() {
        let code: DateCode = "20060814Custom".parse().unwrap();
        assert_eq!(code.date_components(), Some((2006, 8, 14)));
        assert_eq!(code.custom(), "Custom");
        let wire = b"\x42\x0e20060814Custom";
        assert!(
            Type::from(code.clone())
                .to_le_stream()
                .eq(wire.iter().copied())
        );
        let raw = Type::from_le_stream_exact(wire.iter().copied()).unwrap();
        assert_eq!(DateCode::try_from(raw).unwrap(), code);
        assert_eq!(
            String::<16>::from(code).try_as_str().unwrap(),
            "20060814Custom"
        );
        assert!("-00010102".parse::<DateCode>().is_err());
        assert!("20060230".parse::<DateCode>().is_err());
        assert!(DateCode::from_ymd(10_000, 1, 2, CustomString::new()).is_err());
        assert_eq!(
            "20000229123456789".parse::<DateCode>(),
            Err(ParseError::CustomPartTooLong)
        );
        let leap_day: DateCode = "00000229".parse().unwrap();
        assert_eq!(leap_day.date_components(), Some((0, 2, 29)));
        assert_eq!(
            String::<16>::from(leap_day).try_as_str().unwrap(),
            "00000229"
        );
    }

    #[test]
    fn jiff_date_code_conversions_use_the_same_calendar_fields() {
        let date = civil::date(2000, 2, 29);
        let actual = DateCode::new(date, CustomString::new()).unwrap();
        assert_eq!(actual.date(), Some(date));
        assert_eq!(
            actual,
            DateCode::from_ymd(2000, 2, 29, CustomString::new()).unwrap()
        );
        assert!(DateCode::new(civil::date(-1, 2, 28), CustomString::new()).is_err());
    }
}
