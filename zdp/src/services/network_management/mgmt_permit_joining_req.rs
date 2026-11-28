use core::fmt::Formatter;

use le_stream::{FromLeStream, ToLeStream};
use zb_core::types::tlv::Tlv;

use crate::MgmtPermitJoiningRsp;
use crate::storage::Tlvs;

const MAXIMUM_PERMIT_DURATION: u8 = 0xfe;
const TC_SIGNIFICANCE: u8 = 1;

/// Duration for which Zigbee joining may be permitted, in seconds.
#[derive(Clone, Copy, Debug, Eq, PartialEq, Hash, ToLeStream)]
pub struct PermitDuration(u8);

impl PermitDuration {
    /// Duration that disables joining.
    pub const CLOSED: Self = Self(0);

    /// Maximum duration for an individual permit-joining request.
    pub const MAX: Self = Self(MAXIMUM_PERMIT_DURATION);

    /// Return the duration in seconds.
    #[must_use]
    pub const fn seconds(self) -> u8 {
        self.0
    }
}

impl TryFrom<u8> for PermitDuration {
    type Error = u8;

    fn try_from(seconds: u8) -> Result<Self, Self::Error> {
        (seconds <= MAXIMUM_PERMIT_DURATION)
            .then_some(Self(seconds))
            .ok_or(seconds)
    }
}

impl FromLeStream for PermitDuration {
    fn from_le_stream<I>(mut bytes: I) -> Option<Self>
    where
        I: Iterator<Item = u8>,
    {
        Some(Self(bytes.next()?.min(MAXIMUM_PERMIT_DURATION)))
    }
}

crate::zdp_command! {
    /// Service for management permit joining request.
    MgmtPermitJoiningReq => Mgmt_Permit_Joining_req;
    cluster_id: 0x0036;
    group: NetworkManagement;
    response: MgmtPermitJoiningRsp;
    fields {
        duration: PermitDuration,
        tc_significance: u8,
        tlv_data: Tlvs,
    }
    constructor {
        /// Create a permit-joining request with the required Trust Center significance.
        ///
        /// Returns `None` when the TLVs include a duplicate tag or a TLV
        /// scoped to another command.
        #[must_use]
        pub fn new(duration: PermitDuration, tlv_data: Tlvs) -> Option<Self> {
            crate::tlv::validate_shared_tlvs(&tlv_data, false)?;
            Some(Self { duration, tc_significance: TC_SIGNIFICANCE, tlv_data })
        }
    }
    getters {
        /// Returns the duration.
        #[must_use]
        pub const fn duration(&self) -> PermitDuration {
            self.duration
        }

        /// Return the significance used by the Trust Center after legacy normalization.
        #[must_use]
        pub const fn tc_significance(&self) -> bool {
            self.tc_significance == TC_SIGNIFICANCE
        }

        /// Returns the TLV data.
        #[must_use]
        pub fn tlv_data(&self) -> &[Tlv] {
            &self.tlv_data
        }
    }
    display {
        fn fmt(&self, f: &mut Formatter<'_>) -> core::fmt::Result {
            write!(
                f,
                "{} {{ duration: {:#04X}, tc_significance: {}, tlv_data: {:?} }}",
                Self::NAME,
                self.duration.seconds(),
                self.tc_significance(),
                self.tlv_data
            )
        }
    }
    le_stream {
        from {
            fn from_le_stream<I>(mut bytes: I) -> Option<Self>
            where
                I: Iterator<Item = u8>,
            {
                let duration = PermitDuration::from_le_stream(&mut bytes)?;
                bytes.next()?;
                let tlv_data = crate::tlv::read_tlvs(bytes, |_| false)?;
                Some(Self { duration, tc_significance: TC_SIGNIFICANCE, tlv_data })
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use le_stream::{FromLeStream, ToLeStream};

    use super::{MgmtPermitJoiningReq, PermitDuration};

    #[test]
    fn permit_joining_normalizes_legacy_duration_and_significance() {
        assert!(PermitDuration::try_from(0xff).is_err());
        let decoded = MgmtPermitJoiningReq::from_le_stream([0xff, 0].into_iter()).unwrap();
        assert_eq!(decoded.duration(), PermitDuration::MAX);
        assert!(decoded.tc_significance());
        assert!(decoded.to_le_stream().eq([0xfe, 1]));

        let closed = MgmtPermitJoiningReq::new(PermitDuration::CLOSED, Default::default()).unwrap();
        assert!(closed.to_le_stream().eq([0, 1]));
        assert!(MgmtPermitJoiningReq::from_le_stream([0xfe].into_iter()).is_none());
    }
}
