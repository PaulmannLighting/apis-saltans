use std::num::NonZeroUsize;

use zb_aps::apsde::NetworkAddress;
use zb_core::IeeeAddress;
use zb_core::short_id::Device;
use zb_zdp::{IeeeAddrReq, NwkAddrReq};

/// An End Device entry from the local Zigbee neighbor table.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct AssociatedDevice {
    /// The End Device's network address.
    pub short_id: Device,

    /// The End Device's IEEE address.
    pub ieee_address: IeeeAddress,
}

/// The NCP information needed to answer Zigbee address discovery requests.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct AddressDiscovery {
    /// The coordinator's local IEEE address.
    pub local_ieee_address: IeeeAddress,

    /// All End Device entries of the local neighbor table, in their report order.
    ///
    /// An empty slice means the NCP confirmed there are no End Device entries.
    pub associated_devices: Box<[AssociatedDevice]>,

    /// Maximum unfragmented APS ASDU length for the destination and ZDP reply options.
    ///
    /// This is the available payload after APS, NWK, and security overhead. It includes room
    /// for the ZDP transaction sequence byte.
    pub max_asdu_length: NonZeroUsize,
}

/// Ownership of the Network Address and IEEE Address ZDO services.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub enum AddressDiscoveryMode {
    /// Firmware processes these commands and forwards indications without requesting a host reply.
    #[default]
    Firmware,

    /// The driver delegates requests and provides an authoritative address discovery snapshot.
    Host,

    /// Neither firmware processing nor the data needed for host processing is available.
    Unavailable,
}

/// An address discovery command offered to the firmware for native handling.
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum AddressDiscoveryCommand {
    /// Lookup by IEEE address.
    Network(NwkAddrReq),

    /// Lookup by short address.
    Ieee(IeeeAddrReq),
}

/// Information needed for firmware to process a delegated ZDO address request.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct AddressDiscoveryRequest {
    /// Originator of the request and destination of any response.
    pub source: NetworkAddress,

    /// Whether the original request was broadcast.
    pub broadcast: bool,

    /// The ZDP sequence to echo in any response.
    pub sequence: u8,

    /// The request command, including its lookup key, type, and start index.
    pub command: AddressDiscoveryCommand,
}
