use core::fmt::Formatter;

use le_stream::FromLeStream;
use zb_core::types::ChannelList;
use zb_core::types::tlv::Tlv;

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
        /// Construct a request containing a Beacon Survey Configuration with unique channel pages.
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
        /// Returns `MISSING_TLV` if the configuration TLV was absent and `INVALID_TLV`
        /// if its channel list is invalid.
        pub fn validate(&self) -> Result<(), Status> {
            let configuration = self.tlvs.iter().find_map(|tlv| match tlv {
                Tlv::Local(local) if local.tag() == BEACON_CONFIGURATION_TAG => Some(local.value()),
                _ => None,
            }).ok_or(Status::MissingTlv)?;
            let channels = ChannelList::from_le_stream(configuration.iter().copied())
                .ok_or(Status::InvalidTlv)?;
            if !channels.has_unique_pages() {
                return Err(Status::InvalidTlv);
            }
            Ok(())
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

#[cfg(test)]
mod tests {
    use le_stream::{FromLeStream, ToLeStream};

    use super::MgmtNwkBeaconSurveyReq;
    use crate::Status;

    #[test]
    fn validates_the_uniqueness_of_beacon_survey_channel_pages() {
        for (wire, expected) in [
            (&[][..], Err(Status::MissingTlv)),
            (
                &[0, 9, 2, 0, 8, 0, 0, 0, 16, 0, 0, 1][..],
                Err(Status::InvalidTlv),
            ),
            (&[0, 9, 2, 0, 8, 0, 0, 8, 0, 0, 0xe0, 1][..], Ok(())),
        ] {
            let request = MgmtNwkBeaconSurveyReq::from_le_stream(wire.iter().copied()).unwrap();
            assert_eq!(request.validate(), expected);
            assert_eq!(
                MgmtNwkBeaconSurveyReq::new(request.tlvs().clone()).is_some(),
                expected.is_ok()
            );
            assert!(request.to_le_stream().eq(wire.iter().copied()));
        }
    }
}
