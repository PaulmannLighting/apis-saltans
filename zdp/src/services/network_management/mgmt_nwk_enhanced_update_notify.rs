use zb_core::ByteSizedVec;

use super::notify_energy::{EnergyValueCountMismatch, NotifyFields, validate_energy_count};
use crate::Status;
use crate::tlv::skip_extensions;

crate::zdp_command! {
    /// Management Network Enhanced Update Notify.
    MgmtNwkEnhancedUpdateNotify => Mgmt_NWK_Enhanced_Update_notify;
    cluster_id: 0x8039;
    group: NetworkManagement;
    fields {
        status: u8,
        scanned_channels: u32,
        total_transmissions: u16,
        transmission_failures: u16,
        energy_values: ByteSizedVec<u8>,
    }
    constructor {
        /// Construct a notification without validating the scan report.
        /// Use `try_new` to verify that the energy count matches the channels scanned.
        #[must_use]
        pub const fn new(
            status: u8,
            scanned_channels: u32,
            total_transmissions: u16,
            transmission_failures: u16,
            energy_values: ByteSizedVec<u8>,
        ) -> Self {
            Self { status, scanned_channels, total_transmissions, transmission_failures, energy_values }
        }

        /// Construct a notification with one energy value per scanned channel.
        ///
        /// # Errors
        /// Returns an error if the channel bitmap and energy list disagree.
        pub fn try_new(
            status: u8,
            scanned_channels: u32,
            total_transmissions: u16,
            transmission_failures: u16,
            energy_values: ByteSizedVec<u8>,
        ) -> Result<Self, EnergyValueCountMismatch> {
            let notification = Self::new(status, scanned_channels, total_transmissions, transmission_failures, energy_values);
            notification.validate()?;
            Ok(notification)
        }
    }
    getters {
        /// Check that the energy list contains one value per scanned channel.
        ///
        /// # Errors
        /// Returns an error if the channel bitmap and energy list disagree.
        pub fn validate(&self) -> Result<(), EnergyValueCountMismatch> {
            validate_energy_count(self.scanned_channels, self.energy_values.len())
        }

        /// Return the status of the response.
        ///
        /// # Errors
        ///
        /// Returns the raw status code if the conversion to a [`Status`] fails.
        pub fn status(&self) -> Result<Status, u8> {
            self.status.try_into()
        }
    }
    le_stream {
        from {
            fn from_le_stream<I>(mut bytes: I) -> Option<Self>
            where
                I: Iterator<Item = u8>,
            {
                let fields = NotifyFields::from_le_stream(&mut bytes)?;
                skip_extensions(bytes)?;
                Self::try_new(fields.status, fields.scanned_channels, fields.total_transmissions, fields.transmission_failures, fields.energy_values).ok()
            }
        }
    }
}
