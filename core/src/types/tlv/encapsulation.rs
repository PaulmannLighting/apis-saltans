use core::iter::once;

use le_stream::{FromLeStream, ToLeStream};

use super::{EncapsulatedGlobal, General, Global, Local, ManufacturerSpecific, Payload, Tag, Tlv};

const GLOBAL_TAG_START: u8 = 64;
const LAST_DEFINED_GLOBAL_TAG: u8 = 76;
const TAGS_PER_WORD: usize = u32::BITS as usize;
const TAG_WORDS: usize = (u8::MAX as usize + 1) / TAGS_PER_WORD;

/// A complete, nonempty list of TLV envelopes.
#[derive(Clone, Debug, Eq, PartialEq, Hash)]
pub(crate) struct Encapsulation(Payload);

/// Iterator over recognized values in an encapsulation.
#[derive(Debug)]
pub struct EncapsulatedIter(<Payload as IntoIterator>::IntoIter);

impl Encapsulation {
    pub(super) fn from_payload(payload: Payload) -> Option<Self> {
        if payload.is_empty() {
            return None;
        }
        let mut bytes = payload.iter().copied();
        let mut seen = [0u32; TAG_WORDS];
        while let Some(tag) = bytes.next() {
            if Global::is_encapsulation_tag(tag) {
                return None;
            }
            if tag != ManufacturerSpecific::TAG {
                let index = usize::from(tag) / TAGS_PER_WORD;
                let mask = 1 << (usize::from(tag) % TAGS_PER_WORD);
                if seen[index] & mask != 0 {
                    return None;
                }
                seen[index] |= mask;
            }

            let tlv = General::from_le_stream(once(tag).chain(&mut bytes))?;
            // A local tag has meaning only in a scope that assigns it.
            if (GLOBAL_TAG_START..=LAST_DEFINED_GLOBAL_TAG).contains(&tag) {
                EncapsulatedGlobal::try_from(tlv).ok()?;
            }
        }
        Some(Self(payload))
    }

    pub(super) fn from_tlvs<T>(tlvs: T) -> Option<Self>
    where
        T: IntoIterator<Item = Tlv<Local, EncapsulatedGlobal>>,
    {
        let mut payload = Payload::new();
        for byte in tlvs.into_iter().flat_map(ToLeStream::to_le_stream) {
            payload.push(byte).ok()?;
        }
        Self::from_payload(payload)
    }

    pub(super) fn payload(&self) -> &[u8] {
        &self.0
    }

    pub(super) fn into_payload(self) -> Payload {
        self.0
    }
}

impl IntoIterator for Encapsulation {
    type Item = Tlv<Local, EncapsulatedGlobal>;
    type IntoIter = EncapsulatedIter;

    fn into_iter(self) -> Self::IntoIter {
        EncapsulatedIter(self.0.into_iter())
    }
}

impl Iterator for EncapsulatedIter {
    type Item = Tlv<Local, EncapsulatedGlobal>;

    fn next(&mut self) -> Option<Self::Item> {
        while let Some(tag) = self.0.next() {
            let raw = General::from_le_stream(once(tag).chain(&mut self.0))?;
            if let Ok(tlv) = Tlv::try_from(raw) {
                return Some(tlv);
            }
        }
        None
    }
}

#[cfg(test)]
mod tests {
    use le_stream::{FromLeStream, ToLeStream};

    use super::{EncapsulatedGlobal, Global, Tlv};
    use crate::types::tlv::{BdbEncapsulation, BeaconAppendixEncapsulation, Payload};

    #[test]
    fn decodes_nested_values_without_an_extra_length_prefix() {
        let wire = [
            73, 13, 0xee, 0, 1, 71, 4, 0x34, 0x12, 1, 0x78, 0x56, 65, 1, 2, 8,
        ];
        let tlv: Tlv = Tlv::from_le_stream(wire.into_iter()).unwrap();
        let Tlv::Global(Global::BeaconAppendixEncapsulation(beacon)) = tlv.clone() else {
            panic!("expected Beacon Appendix");
        };
        let mut inner = beacon.into_iter();
        let Some(Tlv::Global(EncapsulatedGlobal::FragmentationParameters(fragmentation))) =
            inner.next()
        else {
            panic!("expected Fragmentation Parameters after unknown tag");
        };
        assert_eq!(fragmentation.node_id(), 0x1234);
        assert_eq!(fragmentation.maximum_incoming_transfer_unit(), Some(0x5678));
        let Some(Tlv::Global(EncapsulatedGlobal::SupportedKeyNegotiationMethods(methods))) =
            inner.next()
        else {
            panic!("expected Supported Key Negotiation Methods");
        };
        assert_eq!(methods.pre_shared_secrets().bits(), 8);
        assert_eq!(methods.source_device_eui64(), None);
        assert!(tlv.to_le_stream().eq(wire));
    }

    #[test]
    fn rejects_bad_inner_envelopes_and_round_trips_bdb() {
        for inner in [
            &[67, 1, 0][..],
            &[67, 0, 0],
            &[67, 1, 1, 0, 67, 1, 2, 0],
            &[74, 0, 0],
        ] {
            let payload = Payload::from_slice(inner).unwrap();
            assert!(BeaconAppendixEncapsulation::try_from(payload).is_err());
        }
        assert!(BdbEncapsulation::new(Payload::new()).is_none());
        let wire = [74, 2, 0x01, 0, 0xab];
        let tlv: Tlv = Tlv::from_le_stream(wire.into_iter()).unwrap();
        assert!(matches!(tlv, Tlv::Global(Global::BdbEncapsulation(_))));
        assert!(tlv.to_le_stream().eq(wire));
    }
}
