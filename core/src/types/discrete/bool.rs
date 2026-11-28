use le_stream::{FromLeStream, ToLeStream};

use crate::types::Type;

/// `FALSE` value, see 2.6.2.5.
const FALSE: u8 = 0x00;
/// `TRUE` value, see 2.6.2.5.
const TRUE: u8 = 0x01;
/// `non-value`, see 2.6.2.5.
const NON_VALUE: u8 = 0xff;

/// A boolean type, represented as a single byte.
#[cfg_attr(
    feature = "serde",
    derive(serde::Serialize, serde::Deserialize),
    serde(try_from = "u8")
)]
#[derive(Clone, Copy, Debug, Default, Eq, Hash, Ord, PartialEq, PartialOrd, ToLeStream)]
#[repr(transparent)]
pub struct Bool(u8);

impl Bool {
    /// The `true` value.
    pub const TRUE: Self = Self(TRUE);
    /// The `false` value.
    pub const FALSE: Self = Self(FALSE);
    /// The `non-value` (or `null`) value.
    pub const NON_VALUE: Self = Self(NON_VALUE);
}

impl TryFrom<u8> for Bool {
    type Error = u8;

    fn try_from(value: u8) -> Result<Self, Self::Error> {
        match value {
            FALSE | TRUE | NON_VALUE => Ok(Self(value)),
            forbidden => Err(forbidden),
        }
    }
}

impl FromLeStream for Bool {
    fn from_le_stream<I>(bytes: I) -> Option<Self>
    where
        I: Iterator<Item = u8>,
    {
        Self::try_from(u8::from_le_stream(bytes)?).ok()
    }
}

impl From<bool> for Bool {
    fn from(value: bool) -> Self {
        Self(if value { TRUE } else { FALSE })
    }
}

impl TryFrom<Bool> for bool {
    type Error = u8;

    fn try_from(value: Bool) -> Result<Self, Self::Error> {
        match value.0 {
            TRUE => Ok(true),
            FALSE => Ok(false),
            other => Err(other),
        }
    }
}

impl From<Bool> for Type {
    fn from(value: Bool) -> Self {
        Self::Boolean(value)
    }
}

impl TryFrom<Bool> for Option<bool> {
    type Error = u8;

    fn try_from(value: Bool) -> Result<Self, Self::Error> {
        match value.0 {
            TRUE => Ok(Some(true)),
            FALSE => Ok(Some(false)),
            NON_VALUE => Ok(None),
            other => Err(other),
        }
    }
}

impl TryFrom<Type> for Bool {
    type Error = Type;

    fn try_from(typ: Type) -> Result<Self, Self::Error> {
        if let Type::Boolean(value) = typ {
            Ok(value)
        } else {
            Err(typ)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn wire_boolean_accepts_only_the_three_defined_values() {
        use le_stream::{FromLeStream, ToLeStream};

        for byte in u8::MIN..=u8::MAX {
            let decoded = Bool::from_le_stream(core::iter::once(byte));
            assert_eq!(decoded.is_some(), matches!(byte, 0x00 | 0x01 | 0xff));
            if let Some(decoded) = decoded {
                assert_eq!(decoded.to_le_stream().next(), Some(byte));
            }
        }
    }

    #[test]
    fn from_bool_true() {
        let bool_true: Bool = true.into();
        assert_eq!(bool_true, Bool::TRUE);
    }

    #[test]
    fn from_bool_false() {
        let bool_false: Bool = false.into();
        assert_eq!(bool_false, Bool::FALSE);
    }

    #[test]
    fn try_into_bool_true() {
        let result_true: Result<bool, u8> = Bool::TRUE.try_into();
        assert_eq!(result_true, Ok(true));
    }

    #[test]
    fn try_into_bool_false() {
        let result_false: Result<bool, u8> = Bool::FALSE.try_into();
        assert_eq!(result_false, Ok(false));
    }

    #[test]
    fn try_into_bool_non_value() {
        let result_non_value: Result<bool, u8> = Bool::NON_VALUE.try_into();
        assert_eq!(result_non_value, Err(NON_VALUE));
    }

    #[test]
    fn try_into_bool_invalid() {
        let result_non_value: Result<bool, u8> = Bool(32).try_into();
        assert_eq!(result_non_value, Err(32));
    }

    #[test]
    fn try_into_option_bool_true() {
        let result_some_true: Result<Option<bool>, u8> = Bool::TRUE.try_into();
        assert_eq!(result_some_true, Ok(Some(true)));
    }

    #[test]
    fn try_into_option_bool_false() {
        let result_some_false: Result<Option<bool>, u8> = Bool::FALSE.try_into();
        assert_eq!(result_some_false, Ok(Some(false)));
    }

    #[test]
    fn try_into_option_bool_none() {
        let result_none: Result<Option<bool>, u8> = Bool::NON_VALUE.try_into();
        assert_eq!(result_none, Ok(None));
    }

    #[test]
    fn try_into_option_bool_invalid() {
        let result_invalid: Result<Option<bool>, u8> = Bool(0x02).try_into();
        assert_eq!(result_invalid, Err(0x02));
    }
}
