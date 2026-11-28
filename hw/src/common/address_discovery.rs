use std::num::NonZeroUsize;

use zb_core::IeeeAddress;
use zb_core::short_id::Device;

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

    /// End Device entries of the local neighbor table, in their report order.
    pub associated_devices: Box<[AssociatedDevice]>,

    /// Maximum unfragmented APS ASDU length for the destination and ZDP reply options.
    ///
    /// This is the available payload after APS, NWK, and security overhead. It includes room
    /// for the ZDP transaction sequence byte.
    pub max_asdu_length: NonZeroUsize,
}
