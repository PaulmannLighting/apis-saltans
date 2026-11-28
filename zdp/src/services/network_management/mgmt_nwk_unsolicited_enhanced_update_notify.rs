crate::zdp_command! {
    /// Management Network Unsolicited Enhanced Update Notify.
    derive { Copy }
    MgmtNwkUnsolicitedEnhancedUpdateNotify => Mgmt_NWK_Unsolicited_Enhanced_Update_notify;
    cluster_id: 0x803b;
    group: NetworkManagement;
    fields {
        status: u8,
        channel_in_use: u32,
        mac_tx_ucast_total: u16,
        mac_tx_ucast_failures: u16,
        mac_tx_ucast_retries: u16,
        period_minutes: u8,
    }
    getters {
        /// Return the raw status byte reported by the sender.
        #[must_use]
        pub const fn status(self) -> u8 {
            self.status
        }

        /// Return the channel-page bitmap and MAC counters (total, failures, retries).
        #[must_use]
        pub const fn results(self) -> (u32, u16, u16, u16) {
            (self.channel_in_use, self.mac_tx_ucast_total, self.mac_tx_ucast_failures, self.mac_tx_ucast_retries)
        }

        /// Return the measurement period in minutes.
        #[must_use]
        pub const fn period_minutes(self) -> u8 {
            self.period_minutes
        }
    }
}

#[cfg(test)]
mod tests {
    use alloc::vec::Vec;

    use le_stream::ToLeStream;

    use super::MgmtNwkUnsolicitedEnhancedUpdateNotify;
    use crate::{Command, Frame};

    #[test]
    fn notification_includes_status_and_measurement_period() {
        let bytes = [
            0x13, 0x00, 0x00, 0x08, 0x00, 0x00, 0x34, 0x12, 0x67, 0x45, 0x9a, 0x78, 0x2d,
        ];
        let frame = Frame::<Command>::parse_with_cluster_id(0x803b, bytes.into_iter())
            .expect("registered cluster")
            .expect("complete frame");
        let notification = MgmtNwkUnsolicitedEnhancedUpdateNotify::try_from(frame.data().clone())
            .expect("unsolicited update");
        assert_eq!(notification.status(), 0);
        assert_eq!(notification.results(), (0x800, 0x1234, 0x4567, 0x789a));
        assert_eq!(notification.period_minutes(), 45);
        assert_eq!(frame.to_le_stream().collect::<Vec<_>>(), bytes);
        assert!(
            Frame::<Command>::parse_with_cluster_id(
                0x803b,
                bytes[..bytes.len() - 1].iter().copied()
            )
            .expect("registered cluster")
            .is_none()
        );
    }
}
