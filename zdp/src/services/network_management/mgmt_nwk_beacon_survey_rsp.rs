use zb_core::types::tlv::{Global, Tlv};

use crate::Status;
use crate::tlv::CommandTlvs;

const BEACON_RESULTS_TAG: u8 = 1;
const POTENTIAL_PARENTS_TAG: u8 = 2;

/// Whether a Beacon Survey responder supplies the PAN ID conflict counter.
#[derive(Clone, Copy, Debug, Eq, PartialEq, Hash)]
pub enum BeaconSurveyResponder {
    /// The responder must include its PAN ID Conflict Report TLV.
    ConflictReportRequired,

    /// An End Device that lacks the corresponding NIB value may omit the report.
    EndDeviceWithoutConflictCounter,
}

crate::zdp_command! {
    /// Management Network Beacon Survey Response.
    MgmtNwkBeaconSurveyRsp => Mgmt_NWK_Beacon_Survey_rsp;
    cluster_id: 0x803c;
    group: NetworkManagement;
    fields {
        status: u8,
        tlvs: CommandTlvs<0x803c>,
    }
    constructor {
        /// Create a response. Success requires the PAN ID Conflict Report TLV.
        ///
        /// An End Device without the counter can use [`Self::new_success`] with its responder
        /// capability.
        #[must_use]
        pub fn new(response: Result<CommandTlvs<0x803c>, Status>) -> Option<Self> {
            match response {
                Ok(tlvs) => Self::new_success(tlvs, BeaconSurveyResponder::ConflictReportRequired),
                Err(status) if status != Status::Success => Some(Self {
                    status: status.into(),
                    tlvs: CommandTlvs::default(),
                }),
                Err(_) => None,
            }
        }

        /// Create a successful response for a responder with the given counter capability.
        #[must_use]
        pub fn new_success(
            tlvs: CommandTlvs<0x803c>,
            responder: BeaconSurveyResponder,
        ) -> Option<Self> {
            let response = Self::from_success(tlvs)?;
            response.validate_for_responder(responder).ok()?;
            Some(response)
        }

    }
    getters {
        /// Apply the responder's PAN ID Conflict Report requirement after decoding.
        ///
        /// # Errors
        ///
        /// Returns `MISSING_TLV` if a successful response omits a required conflict report.
        pub fn validate_for_responder(&self, responder: BeaconSurveyResponder) -> Result<(), Status> {
            if self.status == u8::from(Status::Success)
                && responder == BeaconSurveyResponder::ConflictReportRequired
                && !self.tlvs.iter().any(|tlv| matches!(tlv, Tlv::Global(Global::PanIdConflictReport(_))))
            {
                return Err(Status::MissingTlv);
            }
            Ok(())
        }

        /// Return the command TLVs.
        #[must_use]
        pub const fn tlvs(&self) -> &CommandTlvs<0x803c> {
            &self.tlvs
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
                let status = bytes.next()?;
                if status == u8::from(Status::Success) {
                    return Self::from_success(CommandTlvs::from_le_stream(bytes)?);
                }
                crate::tlv::skip_extensions(bytes).map(|()| Self { status, tlvs: CommandTlvs::default() })
            }
        }
    }
}

impl MgmtNwkBeaconSurveyRsp {
    fn from_success(tlvs: CommandTlvs<0x803c>) -> Option<Self> {
        (tlvs.has_local(BEACON_RESULTS_TAG) && tlvs.has_local(POTENTIAL_PARENTS_TAG)).then_some(
            Self {
                status: Status::Success.into(),
                tlvs,
            },
        )
    }
}

#[cfg(test)]
mod tests {
    use le_stream::{FromLeStream, ToLeStream};

    use super::{BeaconSurveyResponder, MgmtNwkBeaconSurveyRsp};
    use crate::Status;

    #[test]
    fn success_requires_the_conflict_report_except_for_an_end_device_without_the_counter() {
        let local_only = [0, 1, 3, 1, 2, 3, 4, 2, 3, 0xff, 0xff, 0, 0];
        let conflict_report = [66, 1, 0x34, 0x12];
        let received = MgmtNwkBeaconSurveyRsp::from_le_stream(local_only.into_iter()).unwrap();
        assert_eq!(
            received.validate_for_responder(BeaconSurveyResponder::ConflictReportRequired),
            Err(Status::MissingTlv),
        );
        assert!(MgmtNwkBeaconSurveyRsp::new(Ok(received.tlvs().clone())).is_none());

        let end_device = MgmtNwkBeaconSurveyRsp::new_success(
            received.tlvs().clone(),
            BeaconSurveyResponder::EndDeviceWithoutConflictCounter,
        )
        .unwrap();
        assert_eq!(
            end_device
                .validate_for_responder(BeaconSurveyResponder::EndDeviceWithoutConflictCounter),
            Ok(()),
        );
        assert!(end_device.to_le_stream().eq(local_only));

        let wire = local_only.into_iter().chain(conflict_report);
        let received = MgmtNwkBeaconSurveyRsp::from_le_stream(wire.clone()).unwrap();
        assert_eq!(
            received.validate_for_responder(BeaconSurveyResponder::ConflictReportRequired),
            Ok(()),
        );
        let response = MgmtNwkBeaconSurveyRsp::new(Ok(received.tlvs().clone())).unwrap();
        assert!(response.to_le_stream().eq(wire));

        let failure = MgmtNwkBeaconSurveyRsp::new(Err(Status::NotPermitted)).unwrap();
        assert_eq!(
            failure.validate_for_responder(BeaconSurveyResponder::ConflictReportRequired),
            Ok(())
        );
        assert!(failure.to_le_stream().eq([u8::from(Status::NotPermitted)]));
    }
}
