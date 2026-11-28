use core::ops::RangeInclusive;

use le_stream::{FromLeStream, ToLeStream};
use zb_core::types::Uint16;

use crate::macros::zcl_attribute_newtype;
use crate::{Analog, ReportingType};

const BASE: f32 = 10.0;
const FACTOR: f32 = 10_000.0;
const OFFSET: u16 = 1;
const VALID_LUX_VALUES: RangeInclusive<u32> = 1..=3_576_000;

zcl_attribute_newtype! {
    /// Illuminance in Lux (lx).
    pub ranged struct Lux(u32) = 1..=3_576_000;
}

zcl_attribute_newtype! {
    #[derive(FromLeStream, ToLeStream)]
    /// Measured value of a sensor.
    pub struct MeasuredValue(Uint16) => Uint16;
}

impl MeasuredValue {
    /// The illuminance was below the sensor's measurement range.
    pub const TOO_LOW: Self = Self::new(Uint16::MIN);

    /// The sensor's reading was invalid.
    pub const INVALID: Self = Self::new(Uint16::NONE);

    /// Create a new measured value.
    #[must_use]
    pub fn try_new(measured_value: u16) -> Option<Self> {
        Uint16::try_from(measured_value).map(Self::new).ok()
    }

    /// Create a new measured value from a Lux (lx) value.
    #[must_use]
    pub fn try_from_lux(lux: Lux) -> Option<Self> {
        lux.try_into().ok()
    }

    /// Return the raw value.
    #[must_use]
    pub fn raw_value(self) -> Option<u16> {
        self.into_inner().into()
    }

    /// Return the measured value in Lux (lx).
    #[must_use]
    pub fn lux(self) -> Option<Lux> {
        self.try_into().ok()
    }
}

impl TryFrom<Lux> for MeasuredValue {
    type Error = Lux;

    fn try_from(value: Lux) -> Result<Self, Self::Error> {
        lux_to_measured_value(value.into_inner())
            .map(Uint16::new)
            .map(Self::new)
            .ok_or(value)
    }
}

impl TryFrom<MeasuredValue> for Lux {
    type Error = MeasuredValue;

    fn try_from(value: MeasuredValue) -> Result<Self, Self::Error> {
        value
            .raw_value()
            .and_then(measured_value_to_lux)
            .and_then(Self::try_new)
            .ok_or(value)
    }
}

#[expect(
    clippy::cast_sign_loss,
    clippy::cast_possible_truncation,
    clippy::cast_precision_loss
)]
fn lux_to_measured_value(lux: u32) -> Option<u16> {
    if VALID_LUX_VALUES.contains(&lux) {
        let measured = libm::roundf(FACTOR * libm::log10f(lux as f32)) as u16;
        Some(
            measured
                .saturating_add(OFFSET)
                .min(Uint16::MAX.into_inner()),
        )
    } else {
        None
    }
}

#[expect(clippy::cast_sign_loss, clippy::cast_possible_truncation)]
fn measured_value_to_lux(measured_value: u16) -> Option<u32> {
    measured_value
        .checked_sub(OFFSET)
        .map(|n| libm::roundf(libm::powf(BASE, f32::from(n) / FACTOR)) as u32)
}

impl ReportingType for MeasuredValue {
    type Configuration = Analog<Self>;
}

#[cfg(test)]
mod tests {

    use super::*;

    #[test]
    fn test_lux_to_measured_value() {
        assert_eq!(
            MeasuredValue::try_from(Lux::try_new(1).unwrap())
                .unwrap()
                .raw_value(),
            Some(1)
        );
        assert_eq!(lux_to_measured_value(5), Some(6991));
        assert_eq!(lux_to_measured_value(10), Some(10001));
        assert_eq!(lux_to_measured_value(20), Some(13011));
        assert_eq!(lux_to_measured_value(100), Some(20001));
        assert_eq!(lux_to_measured_value(500), Some(26991));
        assert_eq!(lux_to_measured_value(1000), Some(30001));
        assert_eq!(lux_to_measured_value(1200), Some(30793));
        assert_eq!(lux_to_measured_value(1400), Some(31462));
        assert_eq!(lux_to_measured_value(3_576_000), Some(0xfffe));
    }

    #[test]
    fn highest_illuminance_serializes_as_a_valid_measurement() {
        let highest = MeasuredValue::try_from_lux(Lux::try_new(Lux::MAX).unwrap()).unwrap();
        assert!(highest.to_le_stream().eq([0xfe, 0xff]));
        assert!(MeasuredValue::INVALID.to_le_stream().eq([0xff, 0xff]));
        assert_eq!(MeasuredValue::INVALID.lux(), None);
        assert_eq!(MeasuredValue::TOO_LOW.lux(), None);
    }

    #[test]
    fn test_measured_value_to_lux() {
        assert_eq!(measured_value_to_lux(1), Some(1));
        assert_eq!(measured_value_to_lux(8_000), Some(6));
        assert_eq!(measured_value_to_lux(65534), Some(3_575_197));
        assert_eq!(measured_value_to_lux(65535), Some(3_576_021));
    }

    #[test]
    fn test_measured_value_to_lux_type() {
        assert_eq!(
            Lux::try_from(MeasuredValue::try_new(1).unwrap())
                .unwrap()
                .into_inner(),
            1
        );
    }
}
