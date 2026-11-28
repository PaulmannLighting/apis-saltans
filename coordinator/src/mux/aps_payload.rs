use bytes::Bytes;
use zb_aps::apsde::{IndicationMetadata, ReceivedDestination};
use zb_core::{Cluster, Endpoint, Profile};
use zb_zdp::{Command, IeeeAddrRsp, MgmtNwkEnhancedUpdateReq, NwkAddrRsp};

pub use self::error::ParseApsPayloadError;
use crate::config::PeerFramePolicies;

mod error;

type ZdpFrame = zb_zdp::Frame<Command>;
type ZclFrame = zb_zcl::Frame<zb_zcl::Cluster>;

/// Payloads received on the APS layer.
#[derive(Clone, Debug, Eq, PartialEq, Hash)]
pub enum ApsPayload {
    /// A ZDP frame was received.
    Zdp(ZdpFrame),

    /// A ZDP address reply that needs its originating request to decode the page.
    ZdpAddressReply(Bytes),

    /// A ZCL command was received.
    Zcl(ZclFrame),

    /// A Keep-Alive packet was received.
    KeepAlive,
}

impl ApsPayload {
    /// Parse one APSDE indication ASDU using its protocol metadata.
    ///
    /// # Errors
    ///
    /// Returns an error when the profile, ZDP addressing, cluster identifier, or encoded protocol
    /// frame is invalid.
    pub fn parse<T, K>(
        metadata: &IndicationMetadata<T, K>,
        asdu: Bytes,
        peer_policies: &PeerFramePolicies,
    ) -> Result<Self, ParseApsPayloadError> {
        let profile = match metadata.profile() {
            Ok(profile) => profile,
            Err(profile_id) => return Err(ParseApsPayloadError::InvalidProfile(profile_id)),
        };

        match profile {
            Profile::Network => Self::parse_zdp(metadata, asdu, peer_policies),
            Profile::ZigbeeHomeAutomation
            | Profile::SmartEnergy
            | Profile::TouchLink
            | Profile::BuildingAutomation
            | Profile::HealthCare
            | Profile::RemoteControl => match metadata.cluster() {
                Ok(Cluster::KeepAlive) => Ok(Self::KeepAlive),
                cluster => {
                    let decoder = if matches!(cluster, Ok(Cluster::Groups | Cluster::Scenes)) {
                        peer_policies
                            .names
                            .as_ref()
                            .and_then(|decoders| decoders.for_source(metadata.source()))
                    } else {
                        None
                    };
                    let cluster_id = metadata.cluster_id();
                    let frame = match decoder {
                        Some(decoder) => {
                            ZclFrame::parse_with_name_decoder(cluster_id, asdu.into_iter(), decoder)
                        }
                        None => ZclFrame::parse(cluster_id, asdu.into_iter()),
                    };
                    frame
                        .map(Self::Zcl)
                        .map_err(ParseApsPayloadError::ParseZclFrameError)
                }
            },
        }
    }

    fn parse_zdp<T, K>(
        metadata: &IndicationMetadata<T, K>,
        asdu: Bytes,
        peer_policies: &PeerFramePolicies,
    ) -> Result<Self, ParseApsPayloadError> {
        let source_endpoint = metadata
            .source()
            .endpoint()
            .ok_or_else(|| ParseApsPayloadError::ZdpSourceAddressing(metadata.source()))?
            .get();
        if source_endpoint != Endpoint::Data {
            return Err(ParseApsPayloadError::ZdpSourceEndpoint(source_endpoint));
        }

        let destination = metadata.destination();
        let destination_endpoint = match destination {
            ReceivedDestination::Broadcast { endpoint, .. } => endpoint,
            ReceivedDestination::Network { endpoint, .. }
            | ReceivedDestination::Extended { endpoint, .. } => endpoint.get(),
            ReceivedDestination::Group(_) | ReceivedDestination::ExtendedWithoutEndpoint(_) => {
                return Err(ParseApsPayloadError::ZdpDestinationAddressing(destination));
            }
        };
        if destination_endpoint != Endpoint::Data {
            return Err(ParseApsPayloadError::ZdpDestinationEndpoint(
                destination_endpoint,
            ));
        }

        if matches!(metadata.cluster_id(), NwkAddrRsp::ID | IeeeAddrRsp::ID) && !asdu.is_empty() {
            if matches!(destination, ReceivedDestination::Broadcast { .. }) {
                return Err(ParseApsPayloadError::BroadcastZdpAddressReply);
            }
            return Ok(Self::ZdpAddressReply(asdu));
        }

        if metadata.cluster_id() == MgmtNwkEnhancedUpdateReq::ID {
            let (&sequence, body) = asdu
                .split_first()
                .ok_or(ParseApsPayloadError::InvalidZdpFrame)?;
            let source = metadata.source();
            let policy = peer_policies
                .enhanced_updates
                .as_ref()
                .and_then(|policies| policies.for_source(source))
                .unwrap_or_default();
            let (request, ambiguous) =
                MgmtNwkEnhancedUpdateReq::decode_with_mask_policy(body.iter().copied(), policy)
                    .ok_or(ParseApsPayloadError::InvalidZdpFrame)?;
            if ambiguous {
                log::trace!(
                    "Resolving ambiguous Enhanced Network Update mask from {source:?} with {policy:?}"
                );
            }
            return Ok(Self::Zdp(ZdpFrame::new(sequence, request.into())));
        }

        ZdpFrame::parse_with_cluster_id(metadata.cluster_id(), asdu.into_iter())
            .map_err(ParseApsPayloadError::ZdpClusterId)?
            .map(Self::Zdp)
            .ok_or(ParseApsPayloadError::InvalidZdpFrame)
    }
}
