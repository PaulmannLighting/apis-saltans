use le_stream::{FromLeStream, ToLeStream};
use num_enum::TryFromPrimitive;
use zb_core::IeeeAddress;
use zb_core::types::tlv::{FragmentationParameters, General, Tag, Tlv};

use crate::tlv::{CommandTlvs, LocalTlv};
use crate::{SecurityStartKeyUpdateRsp, Status};

const SELECTED_KEY_NEGOTIATION_TAG: u8 = 0;
const LEGACY_PROTOCOL: u8 = 0;

/// Protocols that may be selected for a Security Start Key Update request.
#[derive(Clone, Copy, Debug, Eq, PartialEq, Hash, TryFromPrimitive)]
#[repr(u8)]
pub enum SelectedKeyNegotiationProtocol {
    /// SPEKE using Curve25519 and AES-MMO-128.
    SpekeAesMmo128 = 1,

    /// SPEKE using Curve25519 and SHA-256.
    SpekeSha256 = 2,
}

/// The pre-shared secret selected for a key update.
#[derive(Clone, Copy, Debug, Eq, PartialEq, Hash, TryFromPrimitive)]
#[repr(u8)]
pub enum SelectedPreSharedSecret {
    /// Symmetric authentication token.
    AuthenticationToken = 0,

    /// Preconfigured link key derived from an installation code.
    InstallationCode = 1,

    /// Variable-length pass code for PAKE protocols.
    PassCode = 2,

    /// Basic authorization key.
    BasicAuthorizationKey = 3,

    /// Administrative authorization key.
    AdministrativeAuthorizationKey = 4,

    /// Anonymous well-known secret.
    Anonymous = 0xff,
}

/// The Selected Key Negotiation Method local TLV of a Security Start Key Update request.
#[derive(Clone, Copy, Debug, Eq, PartialEq, Hash)]
pub struct SelectedKeyNegotiationMethod {
    /// Negotiation protocol.
    pub protocol: SelectedKeyNegotiationProtocol,

    /// Pre-shared secret.
    pub secret: SelectedPreSharedSecret,

    /// IEEE address of the sender.
    pub sender: IeeeAddress,
}

impl From<SelectedKeyNegotiationMethod> for LocalTlv<0x0045> {
    fn from(method: SelectedKeyNegotiationMethod) -> Self {
        let payload = [method.protocol as u8, method.secret as u8]
            .into_iter()
            .chain(method.sender.to_le_stream())
            .collect();
        Self::try_from(General::new(SELECTED_KEY_NEGOTIATION_TAG, payload))
            .expect("typed selected method has the wire length of the local TLV")
    }
}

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
        /// Returns `INV_REQUESTTYPE` for missing TLVs or the legacy protocol selector.
        /// Returns `NO_MATCH` for a reserved protocol or secret selector.
        pub fn new(tlvs: CommandTlvs<0x0045>) -> Result<Self, Status> {
            let request = Self { tlvs };
            request.validate()?;
            Ok(request)
        }
    }
    getters {
        /// Validate the fields of a decoded request. Receivers check Trust Center authorization
        /// before applying these results to a response.
        ///
        /// # Errors
        ///
        /// Returns `INV_REQUESTTYPE` for missing TLVs or the legacy protocol selector.
        /// Returns `NO_MATCH` for a reserved protocol or secret selector.
        pub fn validate(&self) -> Result<(), Status> {
            let has_fragmentation = self.tlvs.iter().any(
                |tlv| matches!(tlv, Tlv::Global(global) if global.tag() == FragmentationParameters::TAG),
            );
            if !has_fragmentation {
                return Err(Status::InvalidRequestType);
            }
            self.selected_method().map(drop)
        }

        /// Return the selected protocol, secret, and sender from the local TLV.
        ///
        /// # Errors
        ///
        /// Returns `INV_REQUESTTYPE` for a missing method or the legacy protocol selector.
        /// Returns `NO_MATCH` for a reserved protocol or secret selector.
        pub fn selected_method(&self) -> Result<SelectedKeyNegotiationMethod, Status> {
            let value = self.tlvs.iter().find_map(|tlv| match tlv {
                Tlv::Local(local) if local.tag() == SELECTED_KEY_NEGOTIATION_TAG => Some(local.value()),
                _ => None,
            }).ok_or(Status::InvalidRequestType)?;
            let [protocol, secret, address @ ..] = value else {
                return Err(Status::InvalidTlv);
            };
            if *protocol == LEGACY_PROTOCOL {
                return Err(Status::InvalidRequestType);
            }
            Ok(SelectedKeyNegotiationMethod {
                protocol: (*protocol).try_into().map_err(|_| Status::NoMatch)?,
                secret: (*secret).try_into().map_err(|_| Status::NoMatch)?,
                sender: IeeeAddress::from_le_stream(address.iter().copied()).ok_or(Status::InvalidTlv)?,
            })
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
    use zb_core::IeeeAddress;
    use zb_core::types::tlv::{FragmentationParameters, Global, Tlv};

    use super::{
        SecurityStartKeyUpdateReq, SelectedKeyNegotiationMethod, SelectedKeyNegotiationProtocol,
        SelectedPreSharedSecret,
    };
    use crate::tlv::{CommandTlvs, LocalTlv};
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
            assert_eq!(received.validate(), Err(Status::InvalidRequestType));
            assert_eq!(
                SecurityStartKeyUpdateReq::new(received.tlvs().clone()),
                Err(Status::InvalidRequestType)
            );
        }
    }

    #[test]
    fn key_update_selectors_preserve_the_anonymous_secret_and_reject_reserved_values() {
        let method = SelectedKeyNegotiationMethod {
            protocol: SelectedKeyNegotiationProtocol::SpekeSha256,
            secret: SelectedPreSharedSecret::Anonymous,
            sender: IeeeAddress::new(8, 7, 6, 5, 4, 3, 2, 1),
        };
        let fragment = FragmentationParameters::new(0x1234, None, None);
        let tlvs = CommandTlvs::try_from_iter([
            Tlv::Local(method.into()),
            Tlv::Global(Global::FragmentationParameters(fragment)),
        ])
        .unwrap();
        let request = SecurityStartKeyUpdateReq::new(tlvs).unwrap();
        assert_eq!(request.selected_method(), Ok(method));
        let mut wire = [0, 9, 2, 0xff, 1, 2, 3, 4, 5, 6, 7, 8, 71, 1, 0x34, 0x12];
        assert!(request.to_le_stream().eq(wire));

        for (protocol, secret, status) in [
            (0, 0xff, Status::InvalidRequestType),
            (3, 0xff, Status::NoMatch),
            (2, 5, Status::NoMatch),
            (1, 0xfe, Status::NoMatch),
        ] {
            wire[2] = protocol;
            wire[3] = secret;
            let received = SecurityStartKeyUpdateReq::from_le_stream(wire.into_iter()).unwrap();
            assert_eq!(received.validate(), Err(status));
            assert_eq!(
                SecurityStartKeyUpdateReq::new(received.tlvs().clone()),
                Err(status)
            );
        }

        let mut node_desc_method: [u8; 10] = wire[2..12].try_into().unwrap();
        node_desc_method[0] = 0;
        node_desc_method[1] = 0xff;
        assert!(LocalTlv::<0x8002>::new(0, &node_desc_method).is_some());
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
