use core::iter::Chain;

use heapless::Vec;
use le_stream::{FromLeStream, ToLeStream};

use crate::types::tlv::Tag;

const MAX_VALUE_BYTES: usize = u8::MAX as usize + 1;
const MANUFACTURER_ID_BYTES: usize = size_of::<u16>();

/// Opaque manufacturer data that fits after the manufacturer ID in a TLV value.
pub type Data = Vec<u8, { MAX_VALUE_BYTES - MANUFACTURER_ID_BYTES }, u8>;

/// Manufacturer Specific Global TLV.
#[derive(Clone, Debug, Eq, PartialEq, Hash)]
pub struct ManufacturerSpecific {
    manufacturer_id: u16,
    data: Data,
}

impl ManufacturerSpecific {
    /// Create a TLV from a manufacturer ID and optional opaque data.
    #[must_use]
    pub const fn new(manufacturer_id: u16, data: Data) -> Self {
        Self {
            manufacturer_id,
            data,
        }
    }

    /// Get the manufacturer ID.
    #[must_use]
    pub const fn manufacturer_id(&self) -> u16 {
        self.manufacturer_id
    }

    /// Get the manufacturer specific data.
    #[must_use]
    pub fn data(&self) -> &[u8] {
        &self.data
    }
}

impl Tag for ManufacturerSpecific {
    const TAG: u8 = 64;
}

impl FromLeStream for ManufacturerSpecific {
    fn from_le_stream<I>(mut bytes: I) -> Option<Self>
    where
        I: Iterator<Item = u8>,
    {
        let manufacturer_id = u16::from_le_stream(&mut bytes)?;
        let mut data = Data::new();
        for byte in bytes {
            data.push(byte).ok()?;
        }
        Some(Self::new(manufacturer_id, data))
    }
}

impl ToLeStream for ManufacturerSpecific {
    type Iter = Chain<<u16 as ToLeStream>::Iter, <Data as IntoIterator>::IntoIter>;

    fn to_le_stream(self) -> Self::Iter {
        self.manufacturer_id.to_le_stream().chain(self.data)
    }
}

#[cfg(test)]
mod tests {
    use le_stream::{FromLeStream, ToLeStream};

    use super::{Data, ManufacturerSpecific};
    use crate::types::tlv::{EncapsulatedGlobal, General, Global, Tlv};

    #[test]
    fn outer_tlv_length_delimits_the_manufacturer_data() {
        for (wire, data) in [
            (&[64, 1, 0x34, 0x12][..], &[][..]),
            (
                &[64, 4, 0x34, 0x12, 0xde, 0xad, 0xbe][..],
                &[0xde, 0xad, 0xbe][..],
            ),
        ] {
            let expected = ManufacturerSpecific::new(0x1234, Data::from_slice(data).unwrap());
            let decoded: Tlv = Tlv::from_le_stream(wire.iter().copied()).expect("valid TLV");
            assert_eq!(decoded, Tlv::Global(Global::ManufacturerSpecific(expected)));
            assert!(decoded.to_le_stream().eq(wire.iter().copied()));
        }
        assert!(ManufacturerSpecific::from_le_stream([0x12].into_iter()).is_none());
    }

    #[test]
    fn encapsulated_manufacturer_data_uses_the_same_value_layout() {
        let wire = [64, 3, 0x34, 0x12, 0xde, 0xad];
        let general = General::from_le_stream(wire.into_iter()).unwrap();
        let decoded = EncapsulatedGlobal::try_from(general).unwrap();
        assert!(decoded.to_le_stream().eq(wire));
    }

    #[test]
    fn maximum_manufacturer_data_fits_the_outer_tlv() {
        let data = Data::from_slice(&[0xab; 254]).unwrap();
        let tlv: Tlv = Tlv::Global(Global::ManufacturerSpecific(ManufacturerSpecific::new(
            0, data,
        )));
        let mut bytes = tlv.to_le_stream();
        assert_eq!(bytes.next(), Some(64));
        assert_eq!(bytes.next(), Some(255));
        assert_eq!(bytes.count(), 256);
    }
}
