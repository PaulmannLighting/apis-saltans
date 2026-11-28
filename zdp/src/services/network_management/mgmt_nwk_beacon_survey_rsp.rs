use crate::Status;
use crate::tlv::CommandTlvs;

const BEACON_RESULTS_TAG: u8 = 1;
const POTENTIAL_PARENTS_TAG: u8 = 2;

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
        /// Creates a new `MgmtNwkBeaconSurveyRsp`.
        #[must_use]
        pub fn new(response: Result<CommandTlvs<0x803c>, Status>) -> Option<Self> {
            match response {
                Ok(tlvs) => Self::from_success(tlvs),
                Err(status) if status != Status::Success => Some(Self {
                    status: status.into(),
                    tlvs: CommandTlvs::default(),
                }),
                Err(_) => None,
            }
        }

    }
    getters {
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
