use core::fmt::Formatter;

pub use self::scan_duration::{InvalidScanCount, ReservedScanDuration, ScanDuration};
use crate::Status;

mod scan_duration;

const PAGE_ZERO_2_4_GHZ_CHANNELS: u32 = 0x07ff_f800;
const SINGLE_CHANNEL: u32 = 1;

crate::zdp_command! {
    /// Management Network Update Request
    MgmtNwkUpdateReq => Mgmt_NWK_Update_req;
    cluster_id: 0x0038;
    group: NetworkManagement;
    fields {
        scan_channels: u32,
        scan_duration: ScanDuration,
    }
    constructor {
        /// Construct a network update request with valid page-zero channels.
        ///
        /// # Errors
        ///
        /// Returns `INV_REQUESTTYPE` for a reserved duration, invalid scan count, or invalid channel selection.
        pub fn new(scan_channels: u32, scan_duration: ScanDuration) -> Result<Self, Status> {
            let request = Self { scan_channels, scan_duration };
            request.validate()?;
            Ok(request)
        }
    }
    getters {
        /// Validate channel selection after structural decoding.
        ///
        /// # Errors
        ///
        /// Returns `INV_REQUESTTYPE` for a reserved duration, invalid scan count, or invalid channel selection.
        pub const fn validate(&self) -> Result<(), Status> {
            if !self.scan_duration.is_valid()
                || self.scan_channels & !PAGE_ZERO_2_4_GHZ_CHANNELS != 0
                || (self.scan_duration.is_scan() && self.scan_channels == 0)
                || (matches!(self.scan_duration, ScanDuration::ChannelChange { .. })
                    && self.scan_channels.count_ones() != SINGLE_CHANNEL)
            {
                Err(Status::InvalidRequestType)
            } else {
                Ok(())
            }
        }

        /// Returns the scan channels.
        #[must_use]
        pub const fn scan_channels(&self) -> u32 {
            self.scan_channels
        }

        /// Returns the scan duration.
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
                crate::tlv::skip_extensions(bytes).map(|()| Self { scan_channels, scan_duration })
            }
        }
    }
}
