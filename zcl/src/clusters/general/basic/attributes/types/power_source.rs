use crate::macros::zcl_attribute_newtype;

zcl_attribute_newtype! {
    /// Device power source attribute.
    pub enum PowerSource: Enum8 {
        /// The power source is unknown.
        Unknown = 0x00,

        /// The power source is mains single phase.
        MainsSinglePhase = 0x01,

        /// The power source is mains 3-phase.
        MainsThreePhase = 0x02,

        /// The power source is a battery.
        Battery = 0x03,

        /// The power source is a DC source.
        DcSource = 0x04,

        /// The power source is an emergency mains supply that is constantly powered.
        EmergencyMainsConstantlyPowered = 0x05,

        /// The power source is an emergency mains supply powered through a transfer switch.
        EmergencyMainsAndTransferSwitch = 0x06,

        /// An unknown primary source with battery backup.
        UnknownWithBackup = 0x80,

        /// Single-phase mains with battery backup.
        MainsSinglePhaseWithBackup = 0x81,

        /// Three-phase mains with battery backup.
        MainsThreePhaseWithBackup = 0x82,

        /// A primary battery with battery backup.
        BatteryWithBackup = 0x83,

        /// A DC source with battery backup.
        DcSourceWithBackup = 0x84,

        /// Constant emergency mains with battery backup.
        EmergencyMainsConstantlyPoweredWithBackup = 0x85,

        /// Emergency mains through a transfer switch with battery backup.
        EmergencyMainsAndTransferSwitchWithBackup = 0x86,
    }
}

impl PowerSource {
    /// Returns whether bit 7 indicates a secondary battery source.
    #[must_use]
    pub const fn has_battery_backup(self) -> bool {
        const BATTERY_BACKUP: u8 = 0x80;
        self as u8 & BATTERY_BACKUP != 0
    }
}

#[cfg(test)]
mod tests {
    use le_stream::{FromLeStream, ToLeStream};
    use zb_core::types::Type;

    use super::PowerSource;

    #[test]
    fn power_source_preserves_the_backup_flag_for_all_primary_sources() {
        for source in 0x00..=0x06 {
            for flag in [0x00, 0x80] {
                let wire = [0x30, source | flag];
                let value = Type::from_le_stream(wire.into_iter()).unwrap();
                let power = PowerSource::try_from(value).unwrap();
                assert_eq!(power.has_battery_backup(), flag != 0);
                assert!(Type::from(power).to_le_stream().eq(wire));
            }
        }
        assert!(PowerSource::try_from(0x87_u8).is_err());
    }
}
