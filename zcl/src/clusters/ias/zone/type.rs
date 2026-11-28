use zb_core::TypeId;
use zb_core::types::{Enum16, Type as ZclType, Uint16};

use crate::{Discrete, ReportingType};

const MANUFACTURER_SPECIFIC_MIN: u16 = 0x8000;
const MANUFACTURER_SPECIFIC_MAX: u16 = 0xfffe;

macro_rules! zone_types {
    ($($(#[$doc:meta])* $name:ident = $value:literal,)+) => {
        impl Type {
            $(
                $(#[$doc])*
                #[allow(non_upper_case_globals, reason = "preserve the existing named zone type constants")]
                pub const $name: Self = Self($value);
            )+
        }

        impl TryFrom<u16> for Type {
            type Error = u16;

            fn try_from(value: u16) -> Result<Self, Self::Error> {
                match value {
                    $($value)|+ | MANUFACTURER_SPECIFIC_MIN..=MANUFACTURER_SPECIFIC_MAX =>
                        Ok(Self(value)),
                    _ => Err(value),
                }
            }
        }
    };
}

/// A standard, manufacturer-specific, or invalid IAS Zone type.
#[cfg_attr(
    feature = "serde",
    derive(serde::Serialize, serde::Deserialize),
    serde(try_from = "u16", into = "u16")
)]
#[derive(Clone, Copy, Debug, Eq, Hash, Ord, PartialEq, PartialOrd)]
#[repr(transparent)]
pub struct Type(u16);

zone_types! {
    /// Standard CIE
    StandardCie = 0x0000,

    /// Motion sensor
    MotionSensor = 0x000d,

    /// Contact switch
    ContactSwitch = 0x0015,

    /// Door/window handle
    DoorWindowHandle = 0x0016,

    /// Fire sensor
    FireSensor = 0x0028,

    /// Water sensor
    WaterSensor = 0x002a,

    /// Carbon monoxide sensor
    CarbonMonoxideSensor = 0x002b,

    /// Personal emergency device
    PersonalEmergencyDevice = 0x002c,

    /// Vibration/movement sensor
    VibrationMovementSensor = 0x002d,

    /// Remote control
    RemoteControl = 0x010f,

    /// Key fob
    KeyFob = 0x0115,

    /// Keypad
    Keypad = 0x021d,

    /// Standard warning device
    StandardWarningDevice = 0x0225,

    /// Glass break sensor
    GlassBreakSensor = 0x0226,

    /// Security repeater
    SecurityRepeater = 0x0229,

    /// Invalid zone type
    Invalid = 0xffff,
}

impl Type {
    /// Returns whether the identifier belongs to the manufacturer-specific range.
    #[must_use]
    pub const fn is_manufacturer_specific(self) -> bool {
        self.0 >= MANUFACTURER_SPECIFIC_MIN && self.0 <= MANUFACTURER_SPECIFIC_MAX
    }
}

impl From<Type> for u16 {
    fn from(value: Type) -> Self {
        value.0
    }
}

impl TypeId for Type {
    const ID: u8 = <Enum16 as TypeId>::ID;
}

impl From<Type> for ZclType {
    fn from(value: Type) -> Self {
        Self::Enum16(Enum16::new(Uint16::new(value.into())))
    }
}

impl TryFrom<Uint16> for Type {
    type Error = Uint16;

    fn try_from(value: Uint16) -> Result<Self, Self::Error> {
        Self::try_from(value.into_inner()).map_err(|_| value)
    }
}

impl TryFrom<ZclType> for Type {
    type Error = ZclType;

    fn try_from(value: ZclType) -> Result<Self, Self::Error> {
        if let ZclType::Enum16(value) = value {
            Self::try_from(value.into_inner()).map_err(|_| ZclType::Enum16(value))
        } else {
            Err(value)
        }
    }
}

impl ReportingType for Type {
    type Configuration = Discrete<Self>;
}

#[cfg(test)]
mod tests {
    use le_stream::{FromLeStream, ToLeStream};

    use super::{Type, ZclType};

    #[test]
    fn zone_type_preserves_manufacturer_specific_boundaries() {
        for (wire, custom) in [
            ([0x31, 0x0d, 0], false),
            ([0x31, 0, 0x80], true),
            ([0x31, 0xfe, 0xff], true),
            ([0x31, 0xff, 0xff], false),
        ] {
            let zone = Type::try_from(ZclType::from_le_stream(wire.into_iter()).unwrap()).unwrap();
            assert_eq!(zone.is_manufacturer_specific(), custom);
            assert!(ZclType::from(zone).to_le_stream().eq(wire));
        }
        assert_eq!(Type::try_from(0x7fff), Err(0x7fff));
    }
}
