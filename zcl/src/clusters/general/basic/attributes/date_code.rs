use core::fmt::{Display, Formatter, Write};
use core::str::{FromStr, Utf8Error};

use chrono::{Datelike, NaiveDate};
use either::{Either, Left, Right};
#[cfg(feature = "serde")]
use serde::de::{self, MapAccess, Visitor};
#[cfg(feature = "serde")]
use serde::{Deserialize, Deserializer, Serialize, Serializer};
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

#[cfg(feature = "serde")]
#[derive(Deserialize)]
#[serde(rename = "DateCode")]
enum TaggedDateCode {
    Empty,

    NonValue,

    Dated(ManufactureDateCode),
}

#[cfg(feature = "serde")]
#[derive(Deserialize)]
struct ReadableDateCode {
    date: Option<NaiveDate>,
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
                DateCode::new(date, custom).map_err(de::Error::custom)
            }
            (None, None, Some(dated)) => Ok(DateCode::Dated(dated)),
            _ => Err(de::Error::custom("invalid manufacture date code")),
        }
    }
}

#[cfg(feature = "serde")]
impl<'de> Deserialize<'de> for DateCode {
    fn deserialize<D>(deserializer: D) -> Result<Self, D::Error>
    where
        D: Deserializer<'de>,
    {
        if deserializer.is_human_readable() {
            deserializer.deserialize_any(DateCodeVisitor)
        } else {
            Ok(match TaggedDateCode::deserialize(deserializer)? {
                TaggedDateCode::Empty => Self::Empty,
                TaggedDateCode::NonValue => Self::NonValue,
                TaggedDateCode::Dated(date) => Self::Dated(date),
            })
        }
    }
}

#[cfg(feature = "serde")]
impl Serialize for DateCode {
    fn serialize<S>(&self, serializer: S) -> Result<S::Ok, S::Error>
    where
        S: Serializer,
    {
        match self {
            Self::Empty => serializer.serialize_unit_variant("DateCode", 0, "Empty"),
            Self::NonValue => serializer.serialize_unit_variant("DateCode", 1, "NonValue"),
            Self::Dated(value) if serializer.is_human_readable() => value.serialize(serializer),
            Self::Dated(value) => {
                serializer.serialize_newtype_variant("DateCode", 2, "Dated", value)
            }
        }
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

    #[cfg(feature = "serde")]
    #[test]
    fn dated_codes_keep_the_legacy_json_representation() {
        const DATED: &str = r#"{"date":"2006-08-14","custom":"Custom"}"#;
        const TAGGED: &str = r#"{"Dated":{"date":"2006-08-14","custom":"Custom"}}"#;
        let date: DateCode = serde_json::from_str(DATED).unwrap();
        assert_eq!(date.date(), NaiveDate::from_ymd_opt(2006, 8, 14));
        assert_eq!(serde_json::from_str::<DateCode>(TAGGED).unwrap(), date);
        assert_eq!(serde_json::to_string(&date).unwrap(), DATED);
        for (json, value) in [
            (r#""Empty""#, DateCode::Empty),
            (r#""NonValue""#, DateCode::NonValue),
        ] {
            assert_eq!(serde_json::from_str::<DateCode>(json).unwrap(), value);
            assert_eq!(serde_json::to_string(&value).unwrap(), json);
        }
        assert!(serde_json::from_str::<DateCode>(&DATED.replace("2006", "+10000")).is_err());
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
