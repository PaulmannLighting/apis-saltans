use num_enum::{IntoPrimitive, TryFromPrimitive};
use zb_core::TypeId;
use zb_core::types::{Type, Uint8};

use crate::{Analog, ReportingType};

/// Direction of the color loop.
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[derive(
    Clone, Copy, Debug, Eq, Hash, IntoPrimitive, Ord, PartialEq, PartialOrd, TryFromPrimitive,
)]
#[num_enum(error_type(name = u8, constructor = core::convert::identity))]
#[repr(u8)]
pub enum ColorLoopDirection {
    /// Decrement `EnhancedCurrentHue`.
    Decrement = 0x00,

    /// Increment `EnhancedCurrentHue`.
    Increment = 0x01,
}

impl TypeId for ColorLoopDirection {
    const ID: u8 = <Uint8 as TypeId>::ID;
}

impl From<ColorLoopDirection> for Type {
    fn from(value: ColorLoopDirection) -> Self {
        Self::Uint8(Uint8::new(value as u8))
    }
}

impl TryFrom<Uint8> for ColorLoopDirection {
    type Error = Uint8;

    fn try_from(value: Uint8) -> Result<Self, Self::Error> {
        Self::try_from(value.into_inner()).map_err(|_| value)
    }
}

impl TryFrom<Type> for ColorLoopDirection {
    type Error = Type;

    fn try_from(value: Type) -> Result<Self, Self::Error> {
        if let Type::Uint8(value) = value {
            Self::try_from(value).map_err(Type::Uint8)
        } else {
            Err(value)
        }
    }
}

impl ReportingType for ColorLoopDirection {
    type Configuration = Analog<Uint8>;
}

#[cfg(test)]
mod tests {
    use le_stream::{FromLeStream, ToLeStream};
    use zb_core::types::Type;

    use super::ColorLoopDirection;

    #[test]
    fn loop_direction_matches_the_unsigned_attribute_and_command_values() {
        for (wire, direction) in [
            ([0x20, 0x00], ColorLoopDirection::Decrement),
            ([0x20, 0x01], ColorLoopDirection::Increment),
        ] {
            let value = Type::from_le_stream(wire.into_iter()).unwrap();
            assert_eq!(ColorLoopDirection::try_from(value), Ok(direction));
            assert!(Type::from(direction).to_le_stream().eq(wire));
        }
        assert!(
            ColorLoopDirection::try_from(Type::from_le_stream([0x20, 0x02].into_iter()).unwrap())
                .is_err()
        );
    }
}
