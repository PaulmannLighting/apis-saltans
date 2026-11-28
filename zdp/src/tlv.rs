//! Command-scoped ZDP TLVs.

use core::ops::Deref;

use le_stream::{FromLeStream, ToLeStream};
use zb_core::types::tlv::{
    ClearAllBindingsReqEui64, General, Global, Local, ManufacturerSpecific, Tag, Tlv,
};

use crate::storage::Tlvs;

pub(crate) const FIRST_GLOBAL_TAG: u8 = 64;
const LAST_SUPPORTED_GLOBAL_TAG: u8 = 76;
const TAGS_PER_BITSET_WORD: usize = u32::BITS as usize;
const TAG_BITSET_WORDS: usize = (u8::MAX as usize + 1) / TAGS_PER_BITSET_WORD;
const EUI64_BYTES: usize = 8;
const CHANNEL_PAGE_BYTES: usize = 4;
const BEACON_RESULTS_TAG: u8 = 1;
const POTENTIAL_PARENTS_TAG: u8 = 2;
const MAX_POTENTIAL_PARENTS: u8 = 5;
const MAX_INITIAL_JOIN_METHOD: u8 = 3;
const MAX_ACTIVE_LINK_KEY_TYPE: u8 = 4;

/// A local TLV whose tag and value layout are defined by its ZDP cluster.
#[derive(Clone, Debug, Eq, PartialEq, Hash)]
pub struct LocalTlv<const CLUSTER: u16>(General);

/// A command's consecutive local and global TLVs.
#[derive(Clone, Debug, Eq, PartialEq, Hash)]
pub struct CommandTlvs<const CLUSTER: u16>(Tlvs<LocalTlv<CLUSTER>>);

/// A TLV list cannot be constructed for transmission.
#[derive(Clone, Copy, Debug, Eq, PartialEq, thiserror::Error)]
pub enum TlvListError {
    /// A storage capacity error retained for compatibility.
    #[error("ZDP TLV list capacity exceeded")]
    Capacity,

    /// A non-repeatable tag was supplied more than once.
    #[error("duplicate TLV tag {0:#04x}")]
    Duplicate(u8),
}

#[derive(Default)]
struct SeenTags([u32; TAG_BITSET_WORDS]);

impl SeenTags {
    fn insert(&mut self, tag: u8) -> Result<(), TlvListError> {
        if tag == ManufacturerSpecific::TAG {
            return Ok(());
        }
        let index = usize::from(tag) / TAGS_PER_BITSET_WORD;
        let flag = 1 << (usize::from(tag) % TAGS_PER_BITSET_WORD);
        if self.0[index] & flag != 0 {
            return Err(TlvListError::Duplicate(tag));
        }
        self.0[index] |= flag;
        Ok(())
    }
}

impl<const CLUSTER: u16> LocalTlv<CLUSTER> {
    /// Construct a local TLV when its tag and value have the specified layout.
    #[must_use]
    pub fn new(tag: u8, value: &[u8]) -> Option<Self> {
        General::new(tag, value.try_into().ok()?).try_into().ok()
    }

    /// Return the command-local tag ID.
    #[must_use]
    pub const fn tag(&self) -> u8 {
        self.0.typ()
    }

    /// Return the TLV value bytes, including any extensions.
    #[must_use]
    pub fn value(&self) -> &[u8] {
        self.0.payload()
    }
}

impl<const CLUSTER: u16> TryFrom<General> for LocalTlv<CLUSTER> {
    type Error = u8;

    fn try_from(tlv: General) -> Result<Self, Self::Error> {
        if valid_local_value(CLUSTER, tlv.typ(), tlv.payload()) {
            Ok(Self(tlv))
        } else {
            Err(tlv.typ())
        }
    }
}

impl<const CLUSTER: u16> From<LocalTlv<CLUSTER>> for General {
    fn from(tlv: LocalTlv<CLUSTER>) -> Self {
        tlv.0
    }
}

impl<const CLUSTER: u16> Default for CommandTlvs<CLUSTER> {
    fn default() -> Self {
        Self(Tlvs::default())
    }
}

impl<const CLUSTER: u16> CommandTlvs<CLUSTER> {
    /// Collect TLVs for a command.
    ///
    /// # Errors
    ///
    /// Returns an error for a duplicate tag other than Manufacturer Specific.
    pub fn try_from_iter<I>(tlvs: I) -> Result<Self, TlvListError>
    where
        I: IntoIterator<Item = Tlv<LocalTlv<CLUSTER>>>,
    {
        let mut result = Tlvs::default();
        let mut seen = SeenTags::default();
        for tlv in tlvs {
            let tag = match &tlv {
                Tlv::Local(local) => local.tag(),
                Tlv::Global(global) => global.tag(),
            };
            seen.insert(tag)?;
            result.push(tlv);
        }
        Ok(Self(result))
    }

    /// Check whether the list contains a local tag.
    #[must_use]
    pub fn has_local(&self, tag: u8) -> bool {
        self.iter()
            .any(|tlv| matches!(tlv, Tlv::Local(local) if local.tag() == tag))
    }
}

impl<const CLUSTER: u16> Deref for CommandTlvs<CLUSTER> {
    type Target = [Tlv<LocalTlv<CLUSTER>>];

    fn deref(&self) -> &Self::Target {
        &self.0
    }
}

impl<const CLUSTER: u16> FromLeStream for CommandTlvs<CLUSTER> {
    fn from_le_stream<I>(bytes: I) -> Option<Self>
    where
        I: Iterator<Item = u8>,
    {
        read_tlvs(bytes, |tag| local_scheme(CLUSTER, tag)).map(Self)
    }
}

impl<const CLUSTER: u16> ToLeStream for CommandTlvs<CLUSTER> {
    type Iter = <Tlvs<LocalTlv<CLUSTER>> as ToLeStream>::Iter;

    fn to_le_stream(self) -> Self::Iter {
        self.0.to_le_stream()
    }
}

/// Decode complete envelopes, ignoring unrecognized tags and rejecting duplicate tags.
pub(crate) fn read_tlvs<L, I, F>(mut bytes: I, knows_local: F) -> Option<Tlvs<L>>
where
    L: TryFrom<General, Error = u8>,
    I: Iterator<Item = u8>,
    F: Fn(u8) -> bool,
{
    let mut tlvs = Tlvs::default();
    let mut seen = SeenTags::default();
    while let Some(tag) = bytes.next() {
        let envelope = General::from_le_stream(core::iter::once(tag).chain(&mut bytes))?;
        seen.insert(tag).ok()?;

        let tlv = match tag {
            FIRST_GLOBAL_TAG..=LAST_SUPPORTED_GLOBAL_TAG => match Global::try_from(envelope) {
                Ok(global) => Tlv::Global(global),
                Err(_) if Global::is_encapsulation_tag(tag) => continue,
                Err(_) => return None,
            },
            local if local < FIRST_GLOBAL_TAG && knows_local(local) => {
                Tlv::Local(L::try_from(envelope).ok()?)
            }
            _ => continue,
        };
        tlvs.push(tlv);
    }
    Some(tlvs)
}

/// Validate trailing TLVs for commands whose typed payload ends before them.
pub(crate) fn skip_extensions<I>(bytes: I) -> Option<()>
where
    I: Iterator<Item = u8>,
{
    extensions_have_known_global(bytes).map(|_| ())
}

/// Validate trailing TLVs and report whether any recognized Global TLV decoded successfully.
pub(crate) fn extensions_have_known_global<I>(bytes: I) -> Option<bool>
where
    I: Iterator<Item = u8>,
{
    read_tlvs::<Local, _, _>(bytes, |_| false).map(|tlvs| !tlvs.is_empty())
}

/// Check the tag rules for a list using the shared binding local TLV type.
pub(crate) fn validate_shared_tlvs(tlvs: &[Tlv], allow_binding_tag: bool) -> Option<()> {
    let mut seen = SeenTags::default();
    for tlv in tlvs {
        let tag = match tlv {
            Tlv::Global(global) => global.tag(),
            Tlv::Local(Local::ClearAllBindingsReqEui64(_)) if allow_binding_tag => {
                ClearAllBindingsReqEui64::TAG
            }
            Tlv::Local(_) => return None,
        };
        seen.insert(tag).ok()?;
    }
    Some(())
}

const fn local_scheme(cluster: u16, tag: u8) -> bool {
    matches!(
        (cluster, tag),
        (0x003c | 0x0040..=0x0042 | 0x0045..=0x0047 | 0x8002 | 0x8040 | 0x8042 | 0x8043 | 0x8047, 0)
            | (0x803c, BEACON_RESULTS_TAG | POTENTIAL_PARENTS_TAG)
    )
}

fn valid_local_value(cluster: u16, tag: u8, value: &[u8]) -> bool {
    let minimum = match (cluster, tag) {
        // Beacon survey configuration, results, and potential parents respectively.
        (0x003c, 0) => counted_length(value, 0, CHANNEL_PAGE_BYTES).map(|length| length + 1),
        (0x803c, BEACON_RESULTS_TAG) => Some(4),
        (0x803c, POTENTIAL_PARENTS_TAG) => {
            let count_offset = 3;
            value
                .get(count_offset)
                .filter(|count| **count <= MAX_POTENTIAL_PARENTS)
                .and_then(|_| counted_length(value, count_offset, 3))
        }
        // Public point, token ID, and target IEEE address respectively.
        (0x0040 | 0x8040, 0) => Some(EUI64_BYTES + 32),
        (0x0041, 0) => Some(1),
        (0x0042, 0) => Some(EUI64_BYTES),
        // Selected key negotiation method and device authentication level.
        (0x0045 | 0x8002, 0) => Some(EUI64_BYTES + 2),
        (0x8042, 0) => {
            let &[join_method, link_key_type, ..] = value.get(EUI64_BYTES..).unwrap_or_default()
            else {
                return false;
            };
            if join_method > MAX_INITIAL_JOIN_METHOD || link_key_type > MAX_ACTIVE_LINK_KEY_TYPE {
                return false;
            }
            Some(EUI64_BYTES + 2)
        }
        (0x0046, 0) => counted_length(value, 0, EUI64_BYTES),
        // APS frame counter challenge and response.
        (0x0047, 0) => Some(EUI64_BYTES + 8),
        (0x8047, 0) => Some(EUI64_BYTES + 24),
        (0x8043, 0) => counted_length(value, 0, 2),
        _ => None,
    };
    minimum.is_some_and(|minimum| value.len() >= minimum)
}

fn counted_length(value: &[u8], count_offset: usize, element_size: usize) -> Option<usize> {
    let count = usize::from(*value.get(count_offset)?);
    Some(count_offset + 1 + count * element_size)
}

#[cfg(test)]
mod tests {
    use alloc::vec::Vec;

    use le_stream::{FromLeStream, ToLeStream};

    use super::{CommandTlvs, LocalTlv, TlvListError};
    use crate::{
        MgmtNwkBeaconSurveyReq, MgmtNwkBeaconSurveyRsp, SecurityChallengeReq,
        SecurityRetrieveAuthenticationTokenReq,
    };

    #[test]
    fn local_tag_zero_uses_the_cluster_layout() {
        let token = [0, 0, 69];
        let request = SecurityRetrieveAuthenticationTokenReq::from_le_stream(token.into_iter())
            .expect("authentication token ID");
        assert_eq!(request.to_le_stream().collect::<Vec<_>>(), token);
        assert!(SecurityChallengeReq::from_le_stream(token.into_iter()).is_none());

        let challenge = [0, 15, 1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12, 13, 14, 15, 16];
        assert!(SecurityChallengeReq::from_le_stream(challenge.into_iter()).is_some());
        assert!(LocalTlv::<0x0047>::new(0, &challenge[2..challenge.len() - 1]).is_none());
    }

    #[test]
    fn skips_unknown_envelopes_and_keeps_following_known_tlvs() {
        let bytes = [0xee, 0, 0x83, 0x02, 1, 0x01, 0x02, 0, 0, 69];
        let request = SecurityRetrieveAuthenticationTokenReq::from_le_stream(bytes.into_iter())
            .expect("unknown TLVs are ignored");
        assert_eq!(request.tlvs().len(), 1);
        assert_eq!(request.to_le_stream().collect::<Vec<_>>(), [0, 0, 69]);
        assert!(
            SecurityRetrieveAuthenticationTokenReq::from_le_stream([0xee, 1, 0].into_iter())
                .is_none()
        );
    }

    #[test]
    fn rejects_duplicate_tags_except_manufacturer_specific() {
        let tlv = [64, 1, 0x34, 0x12];
        let manufacturer = tlv.into_iter().chain(tlv).chain(tlv).chain([0, 0, 69]);
        let decoded = SecurityRetrieveAuthenticationTokenReq::from_le_stream(manufacturer)
            .expect("manufacturer TLVs can repeat");
        assert_eq!(decoded.tlvs().len(), 4);
        assert!(
            SecurityRetrieveAuthenticationTokenReq::from_le_stream(
                [0, 0, 69, 0, 0, 69].into_iter()
            )
            .is_none()
        );
        assert!(
            SecurityRetrieveAuthenticationTokenReq::from_le_stream(
                [0xe0, 0, 1, 0xe0, 0, 2].into_iter()
            )
            .is_none()
        );
    }

    #[test]
    fn construction_rejects_duplicate_local_and_global_tags() {
        use zb_core::types::tlv::Tlv;

        let local = Tlv::Local(LocalTlv::new(0, &[69]).unwrap());
        assert_eq!(
            CommandTlvs::<0x0041>::try_from_iter([local.clone(), local]),
            Err(TlvListError::Duplicate(0)),
        );

        let global = Tlv::from_le_stream([67, 1, 0x34, 0x12].into_iter()).unwrap();
        assert_eq!(
            CommandTlvs::<0x0041>::try_from_iter([global.clone(), global]),
            Err(TlvListError::Duplicate(67)),
        );

        let vendor = Tlv::from_le_stream([64, 1, 0x34, 0x12].into_iter()).unwrap();
        assert!(CommandTlvs::<0x0041>::try_from_iter([vendor.clone(), vendor]).is_ok());
    }

    #[test]
    fn malformed_encapsulation_is_discarded_and_bdb_is_preserved() {
        use crate::MgmtPermitJoiningReq;

        let bdb = [74, 2, 1, 0, 0xab];
        let wire = [0xfe, 1, 73, 2, 74, 0, 0].into_iter().chain(bdb);
        let parsed = MgmtPermitJoiningReq::from_le_stream(wire).unwrap();
        assert_eq!(parsed.tlv_data().len(), 1);
        assert!(parsed.to_le_stream().eq([0xfe, 1].into_iter().chain(bdb)));
    }

    #[test]
    fn beacon_survey_checks_required_tlvs_and_complete_records() {
        let request = [0, 5, 1, 0, 8, 0, 0, 1];
        let request_command = MgmtNwkBeaconSurveyReq::from_le_stream(request.into_iter())
            .expect("one complete channel page and configuration");
        assert_eq!(request_command.to_le_stream().collect::<Vec<_>>(), request);
        assert!(MgmtNwkBeaconSurveyReq::from_le_stream([0, 1, 1, 1].into_iter()).is_none());

        let response = [
            0, 1, 3, 1, 2, 3, 4, 2, 6, 0xff, 0xff, 0, 1, 0x34, 0x12, 0x80,
        ];
        let response_command = MgmtNwkBeaconSurveyRsp::from_le_stream(response.into_iter())
            .expect("both required TLVs");
        assert_eq!(
            response_command.to_le_stream().collect::<Vec<_>>(),
            response
        );
        assert!(MgmtNwkBeaconSurveyRsp::from_le_stream(response[..7].iter().copied()).is_none());
        assert!(
            MgmtNwkBeaconSurveyRsp::from_le_stream(
                [0, 1, 3, 1, 2, 3, 4, 2, 3, 0xff, 0xff, 0, 1].into_iter()
            )
            .is_none()
        );
        assert!(MgmtNwkBeaconSurveyRsp::new(Ok(CommandTlvs::default())).is_none());
    }
}
