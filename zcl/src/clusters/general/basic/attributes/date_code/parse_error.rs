use heapless::CapacityError;
use thiserror::Error;

/// Error when parsing a `DateCode`.
#[derive(Clone, Copy, Debug, Eq, Error, Hash, PartialEq)]
pub enum ParseError {
    /// The manufacture date does not have eight decimal digits.
    #[error("manufacture date must use YYYYMMDD")]
    InvalidFormat,

    /// The date within the string is invalid.
    #[error("{0}")]
    InvalidDate(#[from] InvalidCalendarDate),

    /// The custom part of the date code is too long.
    #[error("Custom part of date code is too long.")]
    CustomPartTooLong,
}

/// The Gregorian fields of an impossible manufacture date.
#[derive(Clone, Copy, Debug, Eq, Error, Hash, PartialEq)]
#[error("invalid manufacture date: {year:04}-{month:02}-{day:02}")]
pub struct InvalidCalendarDate {
    /// The year.
    pub year: u16,
    /// The month.
    pub month: u8,
    /// The day of the month.
    pub day: u8,
}

impl From<CapacityError> for ParseError {
    fn from(_: CapacityError) -> Self {
        Self::CustomPartTooLong
    }
}

#[cfg(test)]
mod tests {

    use core::error::Error as _;

    #[test]
    fn invalid_calendar_date_is_retained_as_source() {
        let error = "19000229".parse::<super::super::DateCode>().unwrap_err();
        assert!(error.source().is_some());
    }
}
