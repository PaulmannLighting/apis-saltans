use le_stream::{FromLeStream, ToLeStream};

use crate::Eui64;
use crate::types::tlv::Tag;

const MAX_TLV_VALUE_BYTES: usize = u8::MAX as usize + 1;
const EUI64_BYTES: usize = 8;
const COUNT_BYTES: usize = 1;

/// EUI64 list that fits in the Clear All Bindings Request TLV value.
pub type Addresses =
    heapless::Vec<Eui64, { (MAX_TLV_VALUE_BYTES - COUNT_BYTES) / EUI64_BYTES }, u8>;

/// Clear All Bindings Request EUI64 List.
#[derive(Clone, Debug, Eq, PartialEq, Hash, FromLeStream, ToLeStream)]
pub struct ClearAllBindingsReqEui64 {
    eui64s: Addresses,
}

impl ClearAllBindingsReqEui64 {
    /// Creates a new `ClearAllBindingsReqEui64`.
    #[must_use]
    pub const fn new(eui64s: Addresses) -> Self {
        Self { eui64s }
    }

    /// Returns a reference to the EUI64 list.
    #[must_use]
    pub fn eui64s(&self) -> &[Eui64] {
        &self.eui64s
    }
}

impl Tag for ClearAllBindingsReqEui64 {
    const TAG: u8 = 0x00;
}

#[cfg(test)]
mod tests {
    use le_stream::{FromLeStream, ToLeStream};

    use super::{Addresses, ClearAllBindingsReqEui64};
    use crate::Eui64;
    use crate::types::tlv::General;

    #[test]
    fn eui64_list_cannot_exceed_the_tlv_length() {
        let mut addresses = Addresses::from_slice(&[Eui64::default(); 31]).unwrap();
        assert!(addresses.push(Eui64::default()).is_err());

        let tlv = ClearAllBindingsReqEui64::new(addresses);
        let mut bytes = General::serialize(tlv.clone()).to_le_stream();
        assert_eq!((bytes.next(), bytes.next()), (Some(0), Some(248)));
        assert_eq!(ClearAllBindingsReqEui64::from_le_stream(bytes), Some(tlv));
    }
}
