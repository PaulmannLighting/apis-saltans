use le_stream::{FromLeStream, ToLeStream};
use zb_core::Cluster;
use zb_core::types::{Bool, Int16, Uint8, Uint16};

// The variants identify each position. Their values are unused.
pub(super) const SCENE_FIELD_SETS: &[(u16, &[SceneTableExtension])] = {
    use SceneTableExtension::{
        BarrierPosition, ColorLoopActive, ColorLoopDirection, ColorLoopTime,
        ColorTemperatureMireds, CurrentLevel, CurrentPositionLiftPercentage,
        CurrentPositionTiltPercentage, CurrentSaturation, CurrentX, CurrentY, EnhancedCurrentHue,
        LockState, OccupiedCoolingSetpoint, OccupiedHeatingSetpoint, OnOff, SystemMode,
    };

    &[
        (Cluster::OnOff.as_u16(), &[OnOff(Bool::FALSE)]),
        (Cluster::Level.as_u16(), &[CurrentLevel(Uint8::MIN)]),
        (0x0101, &[LockState(u8::MIN)]),
        (
            0x0102,
            &[
                CurrentPositionLiftPercentage(Uint8::MIN),
                CurrentPositionTiltPercentage(Uint8::MIN),
            ],
        ),
        (0x0103, &[BarrierPosition(Uint8::MIN)]),
        (
            0x0201,
            &[
                OccupiedCoolingSetpoint(Int16::new(0)),
                OccupiedHeatingSetpoint(Int16::new(0)),
                SystemMode(u8::MIN),
            ],
        ),
        (
            Cluster::ColorControl.as_u16(),
            &[
                CurrentX(Uint16::MIN),
                CurrentY(Uint16::MIN),
                EnhancedCurrentHue(Uint16::MIN),
                CurrentSaturation(Uint8::MIN),
                ColorLoopActive(Uint8::MIN),
                ColorLoopDirection(Uint8::MIN),
                ColorLoopTime(Uint16::MIN),
                ColorTemperatureMireds(Uint16::MIN),
            ],
        ),
    ]
};

/// A scene attribute carried in its cluster’s extension field set.
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[derive(Clone, Copy, Debug, Eq, PartialEq, Ord, PartialOrd, Hash)]
pub enum SceneTableExtension {
    /// On/Off state of the device.
    OnOff(Bool),

    /// The current level of the device.
    CurrentLevel(Uint8),

    /// The current X coordinate in the CIE 1931 color space.
    CurrentX(Uint16),

    /// The current Y coordinate in the CIE 1931 color space.
    CurrentY(Uint16),

    /// The enhanced current hue of the light.
    /// Use [`Uint16::into_inner`] to read the full range, including 0xffff.
    EnhancedCurrentHue(Uint16),

    /// The current saturation of the light.
    CurrentSaturation(Uint8),

    /// Indicates whether the color loop is active.
    ColorLoopActive(Uint8),

    /// The direction of the color loop.
    ColorLoopDirection(Uint8),

    /// Color loop time in seconds.
    /// Use [`Uint16::into_inner`] to read the full range, including 0xffff.
    ColorLoopTime(Uint16),

    /// The color temperature of the light in mireds.
    ColorTemperatureMireds(Uint16),

    /// Cooling mode setpoint when room is occupied.
    OccupiedCoolingSetpoint(Int16),

    /// Heating mode setpoint when room is occupied.
    OccupiedHeatingSetpoint(Int16),

    /// Operating mode of the thermostat.
    SystemMode(u8),

    /// State of a door lock.
    LockState(u8),

    /// The current position of a window barrier device.
    CurrentPositionLiftPercentage(Uint8),

    /// The current tilt position of a window barrier device.
    CurrentPositionTiltPercentage(Uint8),

    /// The position of a window barrier device.
    BarrierPosition(Uint8),
}

impl SceneTableExtension {
    pub(super) fn write_value<B>(self, bytes: &mut B)
    where
        B: Extend<u8>,
    {
        match self {
            Self::OnOff(value) => bytes.extend(value.to_le_stream()),
            Self::CurrentLevel(value)
            | Self::CurrentSaturation(value)
            | Self::ColorLoopActive(value)
            | Self::ColorLoopDirection(value)
            | Self::CurrentPositionLiftPercentage(value)
            | Self::CurrentPositionTiltPercentage(value)
            | Self::BarrierPosition(value) => bytes.extend(value.to_le_stream()),
            Self::CurrentX(value)
            | Self::CurrentY(value)
            | Self::EnhancedCurrentHue(value)
            | Self::ColorLoopTime(value)
            | Self::ColorTemperatureMireds(value) => bytes.extend(value.to_le_stream()),
            Self::OccupiedCoolingSetpoint(value) | Self::OccupiedHeatingSetpoint(value) => {
                bytes.extend(value.to_le_stream());
            }
            Self::SystemMode(value) | Self::LockState(value) => bytes.extend([value]),
        }
    }

    pub(super) fn read_value<I>(self, bytes: I) -> Option<Self>
    where
        I: Iterator<Item = u8>,
    {
        Some(match self {
            Self::OnOff(_) => Self::OnOff(Bool::from_le_stream(bytes)?),
            Self::CurrentLevel(_) => Self::CurrentLevel(Uint8::from_le_stream(bytes)?),
            Self::CurrentX(_) => Self::CurrentX(Uint16::from_le_stream(bytes)?),
            Self::CurrentY(_) => Self::CurrentY(Uint16::from_le_stream(bytes)?),
            Self::EnhancedCurrentHue(_) => Self::EnhancedCurrentHue(Uint16::from_le_stream(bytes)?),
            Self::CurrentSaturation(_) => Self::CurrentSaturation(Uint8::from_le_stream(bytes)?),
            Self::ColorLoopActive(_) => Self::ColorLoopActive(Uint8::from_le_stream(bytes)?),
            Self::ColorLoopDirection(_) => Self::ColorLoopDirection(Uint8::from_le_stream(bytes)?),
            Self::ColorLoopTime(_) => Self::ColorLoopTime(Uint16::from_le_stream(bytes)?),
            Self::ColorTemperatureMireds(_) => {
                Self::ColorTemperatureMireds(Uint16::from_le_stream(bytes)?)
            }
            Self::OccupiedCoolingSetpoint(_) => {
                Self::OccupiedCoolingSetpoint(Int16::from_le_stream(bytes)?)
            }
            Self::OccupiedHeatingSetpoint(_) => {
                Self::OccupiedHeatingSetpoint(Int16::from_le_stream(bytes)?)
            }
            Self::SystemMode(_) => Self::SystemMode(u8::from_le_stream(bytes)?),
            Self::LockState(_) => Self::LockState(u8::from_le_stream(bytes)?),
            Self::CurrentPositionLiftPercentage(_) => {
                Self::CurrentPositionLiftPercentage(Uint8::from_le_stream(bytes)?)
            }
            Self::CurrentPositionTiltPercentage(_) => {
                Self::CurrentPositionTiltPercentage(Uint8::from_le_stream(bytes)?)
            }
            Self::BarrierPosition(_) => Self::BarrierPosition(Uint8::from_le_stream(bytes)?),
        })
    }
}
