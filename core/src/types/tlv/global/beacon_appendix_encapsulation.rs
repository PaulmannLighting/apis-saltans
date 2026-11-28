use crate::types::tlv::encapsulation::{EncapsulatedIter, Encapsulation};
use crate::types::tlv::{EncapsulatedGlobal, General, Local, Payload, Tag, Tlv};

/// `BeaconAppendix` Encapsulation Global TLV.
#[derive(Clone, Debug, Eq, PartialEq, Hash)]
pub struct BeaconAppendixEncapsulation(Encapsulation);

impl BeaconAppendixEncapsulation {
    /// Encode and validate the enclosed TLVs.
    #[must_use]
    pub fn new<T>(tlvs: T) -> Option<Self>
    where
        T: IntoIterator<Item = Tlv<Local, EncapsulatedGlobal>>,
    {
        Encapsulation::from_tlvs(tlvs).map(Self)
    }

    /// Return the encoded inner TLV list.
    #[must_use]
    pub fn payload(&self) -> &[u8] {
        self.0.payload()
    }
}

impl Tag for BeaconAppendixEncapsulation {
    const TAG: u8 = 73;
}

impl From<Encapsulation> for BeaconAppendixEncapsulation {
    fn from(value: Encapsulation) -> Self {
        Self(value)
    }
}

impl TryFrom<Payload> for BeaconAppendixEncapsulation {
    type Error = u8;

    fn try_from(payload: Payload) -> Result<Self, Self::Error> {
        Encapsulation::from_payload(payload)
            .map(Self)
            .ok_or(Self::TAG)
    }
}

impl From<BeaconAppendixEncapsulation> for General {
    fn from(value: BeaconAppendixEncapsulation) -> Self {
        Self::new(BeaconAppendixEncapsulation::TAG, value.0.into_payload())
    }
}

impl IntoIterator for BeaconAppendixEncapsulation {
    type Item = Tlv<Local, EncapsulatedGlobal>;

    type IntoIter = EncapsulatedIter;

    fn into_iter(self) -> Self::IntoIter {
        self.0.into_iter()
    }
}
