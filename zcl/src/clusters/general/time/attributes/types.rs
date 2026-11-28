//! Attribute value types of the Time cluster.

use zb_core::types::{Int32, Uint32, UtcTime};

pub use self::time_status::TimeStatus;
use crate::macros::zcl_attribute_newtype;
use crate::{Analog, ReportingType};

mod time_status;

zcl_attribute_newtype! {
    /// Current time.
    pub struct Time(UtcTime) => UtcTime;
}

zcl_attribute_newtype! {
    /// Time zone.
    pub struct TimeZone(Int32) => Int32;
}

zcl_attribute_newtype! {
    /// DST start time.
    pub struct DstStart(Uint32) => Uint32;
}

zcl_attribute_newtype! {
    /// DST end time.
    pub struct DstEnd(Uint32) => Uint32;
}

zcl_attribute_newtype! {
    /// DST time shift.
    pub struct DstShift(Int32) => Int32;
}

zcl_attribute_newtype! {
    /// Standard time.
    pub struct StandardTime(Uint32) => Uint32;
}

zcl_attribute_newtype! {
    /// Local time.
    pub struct LocalTime(Uint32) => Uint32;
}

zcl_attribute_newtype! {
    /// Last time the `Time` attribute was set.
    pub struct LastSetTime(UtcTime) => UtcTime;
}

zcl_attribute_newtype! {
    /// Deadline until which the `Time` attribute can be trusted.
    pub struct ValidUntilTime(UtcTime) => UtcTime;
}

impl ReportingType for Time {
    type Configuration = Analog<UtcTime>;
}

impl ReportingType for TimeZone {
    type Configuration = Analog<Int32>;
}

impl ReportingType for DstStart {
    type Configuration = Analog<Uint32>;
}

impl ReportingType for DstEnd {
    type Configuration = Analog<Uint32>;
}

impl ReportingType for DstShift {
    type Configuration = Analog<Int32>;
}

impl ReportingType for StandardTime {
    type Configuration = Analog<Uint32>;
}

impl ReportingType for LocalTime {
    type Configuration = Analog<Uint32>;
}

impl ReportingType for LastSetTime {
    type Configuration = Analog<UtcTime>;
}

impl ReportingType for ValidUntilTime {
    type Configuration = Analog<UtcTime>;
}

#[cfg(test)]
mod tests {
    use alloc::vec::Vec;

    use le_stream::ToLeStream;
    use zb_core::types::Type;

    use super::{DstEnd, DstStart, LocalTime, StandardTime, Uint32};
    use crate::{Analog, ReportingConfiguration};

    #[test]
    fn time_offsets_and_local_times_use_unsigned_32_bit_values() {
        let value = Type::Uint32(Uint32::new(0x8765_4321));
        assert_eq!(
            Type::from(DstStart::try_from(value.clone()).unwrap()),
            value
        );
        assert_eq!(Type::from(DstEnd::try_from(value.clone()).unwrap()), value);
        assert_eq!(
            Type::from(StandardTime::try_from(value.clone()).unwrap()),
            value
        );
        assert_eq!(
            Type::from(LocalTime::try_from(value.clone()).unwrap()),
            value
        );

        let threshold = Analog::new(2, 60, Uint32::new(3));
        let record = threshold.into_configuration(0x0003);
        #[cfg(not(feature = "alloc"))]
        let record = record.unwrap();
        assert_eq!(
            record.to_le_stream().collect::<Vec<_>>(),
            [0, 3, 0, 0x23, 2, 0, 60, 0, 3, 0, 0, 0]
        );
    }
}
