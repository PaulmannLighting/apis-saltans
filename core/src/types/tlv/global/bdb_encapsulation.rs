use crate::types::tlv::encapsulation::Encapsulation;
use crate::types::tlv::{General, Payload, Tag};

/// Bdb Encapsulation Global TLV.
#[derive(Clone, Debug, Eq, PartialEq, Hash)]
pub struct BdbEncapsulation(Encapsulation);

impl BdbEncapsulation {
    /// Validate an encoded list of BDB TLVs.
    ///
    /// BDB v3.1 defines no local tags. The full value is retained for round trips.
    #[must_use]
    pub fn new(bytes: Payload) -> Option<Self> {
        Encapsulation::from_payload(bytes).map(Self)
    }

    /// Return the encoded inner TLV list.
    #[must_use]
    pub fn payload(&self) -> &[u8] {
        self.0.payload()
    }
}

impl Tag for BdbEncapsulation {
    const TAG: u8 = 74;
}

impl From<Encapsulation> for BdbEncapsulation {
    fn from(value: Encapsulation) -> Self {
        Self(value)
    }
}

impl TryFrom<Payload> for BdbEncapsulation {
    type Error = u8;

    fn try_from(payload: Payload) -> Result<Self, Self::Error> {
        Encapsulation::from_payload(payload)
            .map(Self)
            .ok_or(Self::TAG)
    }
}

impl From<BdbEncapsulation> for General {
    fn from(value: BdbEncapsulation) -> Self {
        Self::new(BdbEncapsulation::TAG, value.0.into_payload())
    }
}
