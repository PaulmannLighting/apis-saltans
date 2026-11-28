use core::fmt::Formatter;

use crate::MgmtNwkBeaconSurveyRsp;
use crate::tlv::CommandTlvs;

crate::zdp_command! {
    /// Management Network Beacon Survey Request.
    MgmtNwkBeaconSurveyReq => Mgmt_NWK_Beacon_Survey_req;
    cluster_id: 0x003c;
    group: NetworkManagement;
    response: MgmtNwkBeaconSurveyRsp;
    fields {
        tlvs: CommandTlvs<0x003c>,
    }
    constructor {
        /// Construct a request containing the Beacon Survey Configuration TLV.
        #[must_use]
        pub fn new(tlvs: CommandTlvs<0x003c>) -> Option<Self> {
            tlvs.has_local(0).then_some(Self { tlvs })
        }
    }
    getters {
        /// Return the command TLVs.
        #[must_use]
        pub const fn tlvs(&self) -> &CommandTlvs<0x003c> {
            &self.tlvs
        }
    }
    display {
        fn fmt(&self, f: &mut Formatter<'_>) -> core::fmt::Result {
            write!(f, "{} {{ tlvs: [", Self::NAME)?;

            let mut tlvs = self.tlvs.iter();
            if let Some(tlv) = tlvs.next() {
                write!(f, "{tlv:?}")?;

                for tlv in tlvs {
                    write!(f, ", {tlv:?}")?;
                }
            }

            write!(f, "] }}")
        }
    }
    le_stream {
        from {
            fn from_le_stream<I>(bytes: I) -> Option<Self>
            where
                I: Iterator<Item = u8>,
            {
                Self::new(CommandTlvs::from_le_stream(bytes)?)
            }
        }
    }
}
