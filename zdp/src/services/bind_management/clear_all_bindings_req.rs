use core::fmt::Formatter;

use zb_core::Eui64;
use zb_core::types::tlv::{ClearAllBindingsReqEui64, Local, Tag, Tlv};

use crate::ClearAllBindingsRsp;
use crate::storage::TlvSlice;

crate::zdp_command! {
    /// Clear All Bindings Request
    ClearAllBindingsReq => Clear_All_Bindings_req;
    cluster_id: 0x002b;
    group: BindManagement;
    response: ClearAllBindingsRsp;
    fields {
        tlvs: TlvSlice,
    }
    constructor {
        /// Create a request containing the mandatory EUI64 list TLV.
        ///
        /// Returns `None` if the required TLV is missing or the list contains
        /// a duplicate tag.
        #[must_use]
        pub fn new(tlvs: TlvSlice) -> Option<Self> {
            crate::tlv::validate_shared_tlvs(&tlvs, true)?;
            tlvs.iter()
                .any(|tlv| matches!(tlv, Tlv::Local(Local::ClearAllBindingsReqEui64(_))))
                .then_some(Self { tlvs })
        }
    }
    getters {
        /// Returns the provided TLVs.
        #[must_use]
        pub fn tlvs(&self) -> &[Tlv] {
            &self.tlvs
        }

        /// Returns an iterator over all EUI64s in the Clear All Bindings Request.
        pub fn eui64s(&self) -> impl Iterator<Item = &'_ Eui64> {
            self.tlvs
                .iter()
                .filter_map(|tlv| {
                    if let Tlv::Local(
                        Local::ClearAllBindingsReqEui64(clear_all_bindings_req_eui64),
                    ) = tlv
                    {
                        Some(clear_all_bindings_req_eui64.eui64s())
                    } else {
                        None
                    }
                })
                .flatten()
        }
    }
    display {
        fn fmt(&self, f: &mut Formatter<'_>) -> core::fmt::Result {
            write!(f, "{} {{ tlvs: {:?} }}", Self::NAME, self.tlvs)
        }
    }
    le_stream {
        from {
            fn from_le_stream<I>(bytes: I) -> Option<Self>
            where
                I: Iterator<Item = u8>,
            {
                let tlvs = crate::tlv::read_tlvs(bytes, |tag| tag == ClearAllBindingsReqEui64::TAG)?;
                #[cfg(feature = "alloc")]
                let tlvs = tlvs.into_boxed_slice();
                Some(Self { tlvs })
            }
        }
    }
}
