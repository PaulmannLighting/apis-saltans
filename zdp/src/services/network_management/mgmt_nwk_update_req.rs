use core::fmt::Formatter;

pub use self::scan_duration::ScanDuration;

mod scan_duration;

crate::zdp_command! {
    /// Management Network Update Request
    MgmtNwkUpdateReq => Mgmt_NWK_Update_req;
    cluster_id: 0x0038;
    group: NetworkManagement;
    fields {
        scan_channels: u32,
        scan_duration: ScanDuration,
    }
    getters {
        /// Returns the scan channels.
        #[must_use]
        pub const fn scan_channels(&self) -> u32 {
            self.scan_channels
        }

        /// Returns the validated scan duration.
        #[must_use]
        pub const fn scan_duration(&self) -> ScanDuration {
            self.scan_duration
        }
    }
    display {
        fn fmt(&self, f: &mut Formatter<'_>) -> core::fmt::Result {
            write!(
                f,
                "{} {{ scan_channels: {:#010X}, scan_duration: {} }}",
                Self::NAME,
                self.scan_channels,
                self.scan_duration(),
            )
        }
    }
    le_stream {
        from {
            fn from_le_stream<I>(mut bytes: I) -> Option<Self>
            where
                I: Iterator<Item = u8>,
            {
                let scan_channels = u32::from_le_stream(&mut bytes)?;
                let scan_duration = ScanDuration::from_le_stream(&mut bytes)?;
                crate::tlv::skip_extensions(bytes).map(|()| Self::new(scan_channels, scan_duration))
            }
        }
    }
}
