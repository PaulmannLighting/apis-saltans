use core::fmt::Formatter;

use zb_core::types::tlv::{FragmentationParameters, Global, Tlv};

use crate::NodeDescRsp;
use crate::storage::Tlvs;

crate::zdp_command! {
    /// Node Descriptor Request structure.
    NodeDescReq => Node_Desc_req;
    cluster_id: 0x0002;
    group: DeviceAndServiceDiscovery;
    response: NodeDescRsp;
    fields {
        nwk_addr: u16,
        tlvs: Tlvs,
    }
    constructor {
        /// Create a request with Fragmentation Parameters and a valid TLV list.
        ///
        /// Returns `None` if the required TLV is missing or the list contains
        /// a duplicate tag or a TLV scoped to another command.
        #[must_use]
        pub fn new(nwk_addr: u16, tlvs: Tlvs) -> Option<Self> {
            crate::tlv::validate_shared_tlvs(&tlvs, false)?;
            if !tlvs
                .iter()
                .any(|tlv| matches!(tlv, Tlv::Global(Global::FragmentationParameters(_))))
            {
                return None;
            }

            Some(Self { nwk_addr, tlvs })
        }
    }
    getters {
        /// Returns the network address.
        #[must_use]
        pub const fn nwk_addr(&self) -> u16 {
            self.nwk_addr
        }

        /// Returns the TLVs.
        #[must_use]
        pub fn tlvs(&self) -> &[Tlv] {
            &self.tlvs
        }
    }
    display {
        fn fmt(&self, f: &mut Formatter<'_>) -> core::fmt::Result {
            write!(
                f,
                "{} {{ nwk_addr: {:#06X}, tlvs: {:?} }}",
                Self::NAME,
                self.nwk_addr,
                self.tlvs
            )
        }
    }
    le_stream {
        from {
            fn from_le_stream<I>(mut bytes: I) -> Option<Self>
            where
                I: Iterator<Item = u8>,
            {
                let nwk_addr = u16::from_le_stream(&mut bytes)?;
                let tlvs = crate::tlv::read_tlvs(bytes, |_| false)?;
                Some(Self { nwk_addr, tlvs })
            }
        }
    }
}

impl NodeDescReq {
    /// Create a discovery request using the sender's fragmentation parameters.
    #[must_use]
    pub fn with_fragmentation(nwk_addr: u16, fragmentation: FragmentationParameters) -> Self {
        Self {
            nwk_addr,
            tlvs: crate::storage::single_tlv(Tlv::Global(Global::FragmentationParameters(
                fragmentation,
            ))),
        }
    }
}
