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
        let record = threshold.try_into_configuration(0x0003).unwrap();
        assert_eq!(
            record.to_le_stream().collect::<Vec<_>>(),
            [0, 3, 0, 0x23, 2, 0, 60, 0, 3, 0, 0, 0]
        );
    }

    #[cfg(feature = "serde")]
    #[test]
    fn zigbee_calendar_and_time_values_preserve_their_serde_fields_and_wire_bytes() {
        use le_stream::FromLeStream;
        use zb_core::types::{Date, TimeOfDay, UtcTime};

        fn check<T>(wire: [u8; 4], json: &str)
        where
            T: core::fmt::Debug
                + PartialEq
                + FromLeStream
                + ToLeStream
                + serde::Serialize
                + serde::de::DeserializeOwned,
        {
            let value = T::from_le_stream_exact(wire.into_iter()).unwrap();
            assert_eq!(serde_json::to_string(&value).unwrap(), json);
            let decoded = serde_json::from_str::<T>(json).unwrap();
            assert_eq!(decoded, value);
            assert!(decoded.to_le_stream().eq(wire));
        }

        check::<Date>(
            [255, 2, 29, 255],
            r#"{"year":255,"month":2,"day_of_month":29,"day_of_week":255}"#,
        );
        check::<TimeOfDay>(
            [12, 34, 56, 78],
            r#"{"hour":12,"minute":34,"second":56,"hundredths":78}"#,
        );
        check::<UtcTime>([0x78, 0x56, 0x34, 0x12], "305419896");
        check::<UtcTime>([0xff; 4], "4294967295");
    }
}
