use core::fmt::Formatter;

use crate::tlv::CommandTlvs;
use crate::{MgmtNwkBeaconSurveyRsp, Status};

const BEACON_CONFIGURATION_TAG: u8 = 0;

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
            let request = Self { tlvs };
            request.validate().ok().map(|()| request)
        }
    }
    getters {
        /// Validate mandatory fields after receiving a request.
        ///
        /// # Errors
        ///
        /// Returns `MISSING_TLV` if the configuration TLV was absent.
        pub fn validate(&self) -> Result<(), Status> {
            if self.tlvs.has_local(BEACON_CONFIGURATION_TAG) {
                Ok(())
            } else {
                Err(Status::MissingTlv)
            }
        }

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
}
