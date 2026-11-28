use le_stream::{FromLeStream, ToLeStream};
use zb_core::TypeId;
use zb_core::types::{Type, Uint16};
use zb_core::units::Mireds;

use crate::{Analog, ReportingType};

/// The current color temperature reading, including its undefined and invalid states.
#[cfg_attr(
    feature = "serde",
    derive(serde::Serialize, serde::Deserialize),
    serde(try_from = "u16", into = "u16")
)]
#[derive(Clone, Copy, Debug, Eq, Hash, Ord, PartialEq, PartialOrd, ToLeStream)]
pub struct ColorTemperatureMireds(u16);

impl ColorTemperatureMireds {
    /// The current color temperature is undefined.
    pub const UNDEFINED: Self = Self(0x0000);

    /// The current color temperature reading is invalid.
    pub const INVALID: Self = Self(0xffff);

    /// Largest numerical reading in mireds.
    pub const MAX: u16 = 0xfeff;

    /// Returns the temperature in mireds when a numerical reading is available.
    #[must_use]
    pub fn mireds(self) -> Option<Mireds> {
        if matches!(self, Self::UNDEFINED | Self::INVALID) {
            None
        } else {
            Mireds::try_new(self.0).ok()
        }
    }
}

impl TryFrom<u16> for ColorTemperatureMireds {
    type Error = u16;

    fn try_from(raw: u16) -> Result<Self, Self::Error> {
        if raw <= Self::MAX || raw == Self::INVALID.0 {
            Ok(Self(raw))
        } else {
            Err(raw)
        }
    }
}

impl From<ColorTemperatureMireds> for u16 {
    fn from(value: ColorTemperatureMireds) -> Self {
        value.0
    }
}

impl FromLeStream for ColorTemperatureMireds {
    fn from_le_stream<I>(bytes: I) -> Option<Self>
    where
        I: Iterator<Item = u8>,
    {
        Self::try_from(u16::from_le_stream(bytes)?).ok()
    }
}

impl TypeId for ColorTemperatureMireds {
    const ID: u8 = Uint16::ID;
}

impl From<ColorTemperatureMireds> for Type {
    fn from(value: ColorTemperatureMireds) -> Self {
        Self::Uint16(Uint16::new(value.0))
    }
}

impl TryFrom<Type> for ColorTemperatureMireds {
    type Error = Type;

    fn try_from(value: Type) -> Result<Self, Self::Error> {
        let raw = Uint16::try_from(value)?;
        Self::try_from(raw.into_inner()).map_err(|_| Type::Uint16(raw))
    }
}

impl ReportingType for ColorTemperatureMireds {
    type Configuration = Analog<Uint16>;
}

#[cfg(test)]
mod tests {
    use le_stream::{FromLeStream, ToLeStream};
    use zb_core::types::Type;

    use super::ColorTemperatureMireds;

    #[test]
    fn current_color_temperature_preserves_both_special_values() {
        for (wire, expected) in [
            ([0x21, 0x00, 0x00], ColorTemperatureMireds::UNDEFINED),
            ([0x21, 0xff, 0xff], ColorTemperatureMireds::INVALID),
        ] {
            let value =
                ColorTemperatureMireds::try_from(Type::from_le_stream(wire.into_iter()).unwrap())
                    .unwrap();
            assert_eq!(value, expected);
            assert_eq!(value.mireds(), None);
            assert!(Type::from(value).to_le_stream().eq(wire));
        }
        let max = ColorTemperatureMireds::from_le_stream([0xff, 0xfe].into_iter()).unwrap();
        assert_eq!(max.mireds().map(u16::from), Some(0xfeff));
        assert!(ColorTemperatureMireds::from_le_stream([0x00, 0xff].into_iter()).is_none());
        assert!(ColorTemperatureMireds::try_from(0xfffe).is_err());
    }
}
