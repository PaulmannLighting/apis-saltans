use zb_core::types::tlv::{FragmentationParameters, Tag, Tlv};

use crate::tlv::CommandTlvs;
use crate::{SecurityStartKeyUpdateRsp, Status};

const SELECTED_KEY_NEGOTIATION_TAG: u8 = 0;

crate::zdp_command! {
    /// Security Start Key Update Request.
    SecurityStartKeyUpdateReq => Security_Start_Key_Update_req;
    cluster_id: 0x0045;
    group: Security;
    response: SecurityStartKeyUpdateRsp;
    fields {
        tlvs: CommandTlvs<0x0045>,
    }
    constructor {
        /// Create an outgoing request with both mandatory TLVs.
        ///
        /// # Errors
        ///
        /// Returns `MISSING_TLV` if either mandatory TLV is absent.
        pub fn new(tlvs: CommandTlvs<0x0045>) -> Result<Self, Status> {
            let request = Self { tlvs };
            request.validate()?;
            Ok(request)
        }
    }
    getters {
        /// Validate mandatory TLVs after structural decoding.
        ///
        /// # Errors
        ///
        /// Returns `MISSING_TLV` if either mandatory TLV is absent.
        pub fn validate(&self) -> Result<(), Status> {
            let has_fragmentation = self.tlvs.iter().any(
                |tlv| matches!(tlv, Tlv::Global(global) if global.tag() == FragmentationParameters::TAG),
            );
            if self.tlvs.has_local(SELECTED_KEY_NEGOTIATION_TAG) && has_fragmentation {
                Ok(())
            } else {
                Err(Status::MissingTlv)
            }
        }

        /// Return the TLVs decoded in this command's scope.
        #[must_use]
        pub const fn tlvs(&self) -> &CommandTlvs<0x0045> {
            &self.tlvs
        }

    }
}

#[cfg(test)]
mod tests {
    use le_stream::{FromLeStream, ToLeStream};

    use super::SecurityStartKeyUpdateReq;
    use crate::{SecurityGetAuthenticationLevelRsp, Status};

    #[test]
    fn key_update_requires_both_tlvs_for_transmission() {
        let packet = [0, 9, 1, 1, 1, 2, 3, 4, 5, 6, 7, 8, 71, 1, 0x34, 0x12];
        let valid = SecurityStartKeyUpdateReq::from_le_stream(packet.into_iter()).unwrap();
        assert!(
            SecurityStartKeyUpdateReq::new(valid.tlvs().clone())
                .unwrap()
                .to_le_stream()
                .eq(packet)
        );
        for incomplete in [&[][..], &packet[..12], &packet[12..]] {
            let received =
                SecurityStartKeyUpdateReq::from_le_stream(incomplete.iter().copied()).unwrap();
            assert_eq!(received.validate(), Err(Status::MissingTlv));
            assert_eq!(
                SecurityStartKeyUpdateReq::new(received.tlvs().clone()),
                Err(Status::MissingTlv)
            );
        }
    }

    #[test]
    fn reserved_authentication_levels_are_rejected() {
        let payload = |join, key| [0, 0, 9, 1, 2, 3, 4, 5, 6, 7, 8, join, key];
        assert!(
            SecurityGetAuthenticationLevelRsp::from_le_stream(payload(3, 4).into_iter()).is_some()
        );
        assert!(
            SecurityGetAuthenticationLevelRsp::from_le_stream(payload(4, 4).into_iter()).is_none()
        );
        assert!(
            SecurityGetAuthenticationLevelRsp::from_le_stream(payload(3, 5).into_iter()).is_none()
        );
    }
}
