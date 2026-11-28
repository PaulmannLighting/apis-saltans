use alloc::vec::Vec;
use core::fmt::Formatter;
use core::iter::once;

use le_stream::FromLeStream;
use zb_core::types::{ChannelList, ConfigurationBitmask};

pub use self::enhanced_update_parameters::EnhancedNwkUpdateParameters;
use crate::tlv::skip_extensions;
use crate::{ScanDuration, Status};

mod enhanced_update_parameters;

const SINGLE_SCAN_PAGE: usize = 1;
const SINGLE_CHANNEL: u32 = 1;

/// Resolve a suffix that can mean either active scanning or the enhanced-active default.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub enum EnhancedUpdateMaskPolicy {
    /// Interpret the leading zero as an explicit mask.
    #[default]
    PreferExplicit,

    /// Interpret the entire suffix as extension TLVs and use the omitted-mask default.
    PreferOmitted,
}

crate::zdp_command! {
    /// Management Network Enhanced Update Request.
    MgmtNwkEnhancedUpdateReq => Mgmt_NWK_Enhanced_Update_req;
    cluster_id: 0x0039;
    group: NetworkManagement;
    fields {
        scan_channels: ChannelList,
        scan_duration: ScanDuration,
        configuration_bitmask: Option<ConfigurationBitmask>,
    }
    constructor {
        /// Creates a new `MgmtNwkEnhancedUpdateReq`.
        ///
        /// # Errors
        ///
        /// Returns `INV_REQUESTTYPE` for an invalid channel selection.
        pub fn new(
            parameters: EnhancedNwkUpdateParameters,
            configuration_bitmask: Option<ConfigurationBitmask>,
        ) -> Result<Self, Status> {
            let single_page = |channel| ChannelList::new(once(channel).collect());
            let (scan_channels, scan_duration) = match parameters {
                EnhancedNwkUpdateParameters::Zero { channel, energy_scan } =>
                    (single_page(channel), ScanDuration::Zero { energy_scan }),
                EnhancedNwkUpdateParameters::One { channel, energy_scan } =>
                    (single_page(channel), ScanDuration::One { energy_scan }),
                EnhancedNwkUpdateParameters::Two { channel, energy_scan } =>
                    (single_page(channel), ScanDuration::Two { energy_scan }),
                EnhancedNwkUpdateParameters::Three { channel, energy_scan } =>
                    (single_page(channel), ScanDuration::Three { energy_scan }),
                EnhancedNwkUpdateParameters::Four { channel, energy_scan } =>
                    (single_page(channel), ScanDuration::Four { energy_scan }),
                EnhancedNwkUpdateParameters::Five { channel, energy_scan } =>
                    (single_page(channel), ScanDuration::Five { energy_scan }),
                EnhancedNwkUpdateParameters::ChannelChange { scan_channels, nwk_update_id } =>
                    (scan_channels, ScanDuration::ChannelChange { nwk_update_id }),
                EnhancedNwkUpdateParameters::AttributeChange {
                    scan_channels, nwk_update_id, nwk_manager_addr,
                } => (scan_channels, ScanDuration::AttributeChange { nwk_update_id, nwk_manager_addr }),
            };
            let request = Self { scan_channels, scan_duration, configuration_bitmask };
            request.validate()?;
            Ok(request)
        }
    }
    getters {
        /// Validate the channel selection and duration of a decoded request.
        ///
        /// # Errors
        ///
        /// Returns `INV_REQUESTTYPE` for a reserved duration, invalid scan count, or invalid channel selection.
        pub fn validate(&self) -> Result<(), Status> {
            let pages = self.scan_channels.pages();
            if !self.scan_duration.is_valid()
                || !self.scan_channels.has_unique_pages()
                || (self.scan_duration.is_scan()
                    && (pages.len() != SINGLE_SCAN_PAGE || pages[0].channels().is_empty()))
                || (matches!(self.scan_duration, ScanDuration::ChannelChange { .. })
                    && pages.iter().map(|page| page.channels().bits().count_ones()).sum::<u32>()
                        != SINGLE_CHANNEL)
            {
                Err(Status::InvalidRequestType)
            } else {
                Ok(())
            }
        }

        /// Returns the scan channels.
        #[must_use]
        pub const fn scan_channels(&self) -> &ChannelList {
            &self.scan_channels
        }

        /// Returns the scan duration.
        #[must_use]
        pub const fn scan_duration(&self) -> ScanDuration {
            self.scan_duration
        }

        /// Returns the decoded configuration bitmask, if present.
        /// An omitted mask implies enhanced active scanning.
        #[must_use]
        pub const fn configuration_bitmask(&self) -> Option<&ConfigurationBitmask> {
            self.configuration_bitmask.as_ref()
        }

        /// Decode a request using a policy for an ambiguous configuration suffix.
        ///
        /// The returned flag is true when both layouts are valid and imply different scan modes.
        /// A policy only affects these conflicting interpretations.
        pub fn decode_with_mask_policy<I>(mut bytes: I, policy: EnhancedUpdateMaskPolicy) -> Option<(Self, bool)>
        where
            I: Iterator<Item = u8>,
        {
            let scan_channels = ChannelList::from_le_stream(&mut bytes)?;
            let scan_duration = ScanDuration::from_le_stream(&mut bytes)?;
            let suffix: Vec<_> = bytes.collect();
            let explicit = suffix.split_first().and_then(|(&mask, extensions)| {
                let mask = ConfigurationBitmask::from_bits(mask)?;
                skip_extensions(extensions.iter().copied())?;
                Some(mask)
            });
            let omitted = skip_extensions(suffix.iter().copied()).is_some();
            let conflict = omitted && explicit.is_some_and(|mask| mask.is_empty());
            let configuration_bitmask = match (explicit, omitted) {
                (None, false) => return None,
                _ if conflict && policy == EnhancedUpdateMaskPolicy::PreferOmitted => None,
                _ => explicit,
            };
            Some((Self { scan_channels, scan_duration, configuration_bitmask }, conflict))
        }
    }
    display {
        fn fmt(&self, f: &mut Formatter<'_>) -> core::fmt::Result {
            write!(f, "{} {{ scan_channels: {}, scan_duration: {}", Self::NAME, self.scan_channels, self.scan_duration)?;
            if let Some(configuration_bitmask) = self.configuration_bitmask {
                write!(f, ", configuration_bitmask: {configuration_bitmask:#04X}")?;
            }
            write!(f, " }}")
        }
    }
    le_stream {
        from {
            fn from_le_stream<I>(bytes: I) -> Option<Self>
            where
                I: Iterator<Item = u8>,
            {
                Self::decode_with_mask_policy(bytes, EnhancedUpdateMaskPolicy::default())
                    .map(|(request, _)| request)
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use alloc::vec::Vec;

    use le_stream::{FromLeStream, ToLeStream};

    use super::{EnhancedUpdateMaskPolicy, MgmtNwkEnhancedUpdateReq};
    use crate::{MgmtNwkUpdateReq, ScanDuration, Status};

    #[test]
    fn configuration_mask_follows_the_fields_selected_by_duration() {
        for (bytes, duration) in [
            (
                &[1, 0, 8, 0, 0, 0, 1, 1][..],
                ScanDuration::Zero { energy_scan: true },
            ),
            (
                &[1, 0, 8, 0, 0, 0xfe, 9, 1][..],
                ScanDuration::ChannelChange { nwk_update_id: 9 },
            ),
            (
                &[1, 0, 8, 0, 0, 0xff, 9, 0x34, 0x12, 1][..],
                ScanDuration::AttributeChange {
                    nwk_update_id: 9,
                    nwk_manager_addr: 0x1234,
                },
            ),
        ] {
            let request = MgmtNwkEnhancedUpdateReq::from_le_stream(bytes.iter().copied())
                .expect("valid request");
            assert_eq!(request.scan_duration(), duration);
            assert_eq!(
                request.configuration_bitmask().map(|mask| mask.bits()),
                Some(1)
            );
            assert_eq!(request.to_le_stream().collect::<Vec<_>>(), bytes);
        }
    }

    #[test]
    fn vendor_suffix_is_distinct_from_the_optional_configuration_mask() {
        let vendor = [64, 1, 0x34, 0x12];
        let basic = [0, 8, 0, 0, 0, 1];
        assert!(MgmtNwkUpdateReq::from_le_stream(basic.into_iter().chain(vendor)).is_some());
        assert!(
            MgmtNwkUpdateReq::from_le_stream(basic.into_iter().chain([1, 0, 3]).chain(vendor))
                .is_some()
        );

        let enhanced = [1, 0, 8, 0, 0, 0, 1];
        let without =
            MgmtNwkEnhancedUpdateReq::from_le_stream(enhanced.into_iter().chain(vendor)).unwrap();
        assert!(without.configuration_bitmask().is_none());
        let unknown = MgmtNwkEnhancedUpdateReq::from_le_stream(
            enhanced.into_iter().chain([2, 0, 3]).chain(vendor),
        )
        .unwrap();
        assert!(unknown.configuration_bitmask().is_none());
        assert!(
            MgmtNwkEnhancedUpdateReq::from_le_stream(enhanced.into_iter().chain([64])).is_none()
        );
        let with =
            MgmtNwkEnhancedUpdateReq::from_le_stream(enhanced.into_iter().chain([1]).chain(vendor))
                .unwrap();
        assert_eq!(
            with.configuration_bitmask().map(|value| value.bits()),
            Some(1)
        );
        assert!(
            MgmtNwkEnhancedUpdateReq::from_le_stream(enhanced.into_iter().chain([64, 1, 0]))
                .is_none()
        );
    }

    #[test]
    fn an_explicit_configuration_survives_an_overlapping_tlv_suffix() {
        let request = [1, 0, 8, 0, 0, 0, 1];
        let manufacturer = || [0x40, 0x3f, 0x34, 0x12].into_iter().chain([0; 62]);
        for configuration in [0, 1] {
            let wire = request
                .into_iter()
                .chain([configuration])
                .chain(manufacturer());
            assert_eq!(wire.clone().count() + 1, 75);
            let decoded = MgmtNwkEnhancedUpdateReq::from_le_stream(wire).unwrap();
            assert_eq!(
                decoded.configuration_bitmask().unwrap().bits(),
                configuration
            );
            assert!(
                decoded
                    .to_le_stream()
                    .eq(request.into_iter().chain([configuration]))
            );
        }

        let no_mask =
            MgmtNwkEnhancedUpdateReq::from_le_stream(request.into_iter().chain(manufacturer()))
                .unwrap();
        assert!(no_mask.configuration_bitmask().is_none());
        let truncated = request.into_iter().chain([0, 0x40, 1, 0x34]);
        assert!(MgmtNwkEnhancedUpdateReq::from_le_stream(truncated).is_none());
    }

    #[test]
    fn manufacturer_tlv_overlaps_are_resolved_by_the_configured_policy() {
        const REQUEST: [u8; 7] = [1, 0, 8, 0, 0, 0, 1];
        const OMITTED: &[u8] = &[0, 0, 3, 0x40, 1, 0x34, 0x12];
        const EXPLICIT: &[u8] = &[0, 2, 5, 0xaa, 0xbb, 0x40, 1, 0x34, 0x12];

        for suffix in [OMITTED, EXPLICIT] {
            let wire = REQUEST.into_iter().chain(suffix.iter().copied());
            let (explicit, conflicting) = MgmtNwkEnhancedUpdateReq::decode_with_mask_policy(
                wire.clone(),
                EnhancedUpdateMaskPolicy::PreferExplicit,
            )
            .unwrap();
            assert!(conflicting);
            assert_eq!(explicit.configuration_bitmask().unwrap().bits(), 0);
            assert_eq!(
                MgmtNwkEnhancedUpdateReq::from_le_stream(wire.clone()),
                Some(explicit)
            );

            let (omitted, conflicting) = MgmtNwkEnhancedUpdateReq::decode_with_mask_policy(
                wire,
                EnhancedUpdateMaskPolicy::PreferOmitted,
            )
            .unwrap();
            assert!(conflicting);
            assert!(omitted.configuration_bitmask().is_none());
            assert!(omitted.to_le_stream().eq(REQUEST));
        }
    }

    #[test]
    fn omission_policy_does_not_change_unambiguous_masks() {
        const REQUEST: [u8; 7] = [1, 0, 8, 0, 0, 0, 1];
        for mask in [0, 1] {
            let (request, conflicting) = MgmtNwkEnhancedUpdateReq::decode_with_mask_policy(
                REQUEST.into_iter().chain([mask]),
                EnhancedUpdateMaskPolicy::PreferOmitted,
            )
            .unwrap();
            assert!(!conflicting);
            assert_eq!(request.configuration_bitmask().unwrap().bits(), mask);
        }
    }

    #[test]
    fn overlapping_unknown_extensions_preserve_an_explicit_configuration() {
        const REQUEST: [u8; 7] = [1, 0, 8, 0, 0, 0, 1];
        const UNKNOWN_EXTENSIONS: [u8; 6] = [0, 3, 2, 1, 0x34, 0x12];

        for mask in [0, 1] {
            let prefix = REQUEST.into_iter().chain([mask]);
            let decoded =
                MgmtNwkEnhancedUpdateReq::from_le_stream(prefix.clone().chain(UNKNOWN_EXTENSIONS))
                    .unwrap();
            assert_eq!(decoded.configuration_bitmask().unwrap().bits(), mask);
            assert!(decoded.to_le_stream().eq(prefix));
        }
    }

    #[test]
    fn reject_missing_manager_addresses() {
        for suffix in [&[0xff, 1][..], &[0xff, 1, 0]] {
            assert!(
                MgmtNwkUpdateReq::from_le_stream(
                    [0, 8, 0, 0].into_iter().chain(suffix.iter().copied())
                )
                .is_none()
            );
            assert!(
                MgmtNwkEnhancedUpdateReq::from_le_stream(
                    [1, 0, 8, 0, 0].into_iter().chain(suffix.iter().copied())
                )
                .is_none()
            );
        }
    }

    #[test]
    fn decoded_network_updates_retain_invalid_counts_and_duplicate_pages_for_status_reporting() {
        for bytes in [
            &[2, 0, 8, 0, 0, 0, 16, 0, 0, 0xff, 0, 0, 0][..],
            &[1, 0, 8, 0, 0, 0, 2],
            &[1, 0, 0, 0, 0, 0, 1],
        ] {
            let request = MgmtNwkEnhancedUpdateReq::from_le_stream(bytes.iter().copied()).unwrap();
            assert_eq!(request.validate(), Err(Status::InvalidRequestType));
            assert_eq!(request.to_le_stream().collect::<Vec<_>>(), bytes);
        }
        for bytes in [[0, 8, 0, 0, 0, 2], [0, 0, 0, 0, 0, 1]] {
            let request = MgmtNwkUpdateReq::from_le_stream(bytes.into_iter()).unwrap();
            assert_eq!(request.validate(), Err(Status::InvalidRequestType));
            assert_eq!(request.to_le_stream().collect::<Vec<_>>(), bytes);
        }

        let wire = [2, 0, 8, 0, 0, 0, 16, 0, 0, 0xff, 0, 0, 0];
        let decoded = MgmtNwkEnhancedUpdateReq::from_le_stream(wire.into_iter()).unwrap();
        let outgoing = super::EnhancedNwkUpdateParameters::AttributeChange {
            scan_channels: decoded.scan_channels().clone(),
            nwk_update_id: 0,
            nwk_manager_addr: 0,
        };
        assert_eq!(
            MgmtNwkEnhancedUpdateReq::new(outgoing, None),
            Err(Status::InvalidRequestType)
        );
    }

    #[test]
    fn network_updates_validate_channel_selection_and_preserve_reserved_duration() {
        let duration = ScanDuration::ChannelChange { nwk_update_id: 9 };
        assert!(MgmtNwkUpdateReq::new(1 << 11, duration).is_ok());
        for channels in [0, 1, 3 << 11, (1 << 27) | (1 << 11)] {
            assert_eq!(
                MgmtNwkUpdateReq::new(channels, duration),
                Err(Status::InvalidRequestType)
            );
        }

        for wire in [
            &[2, 0, 8, 0, 0, 0, 8, 0, 8, 0, 1][..],
            &[2, 0, 8, 0, 0, 0, 8, 0, 8, 0xfe, 9],
            &[1, 0, 8, 0, 0, 0x42],
        ] {
            let update = MgmtNwkEnhancedUpdateReq::from_le_stream(wire.iter().copied()).unwrap();
            assert_eq!(update.validate(), Err(Status::InvalidRequestType));
            assert_eq!(update.to_le_stream().collect::<Vec<_>>(), wire);
        }

        let wire = [0, 8, 0, 0, 0xfd];
        let update = MgmtNwkUpdateReq::from_le_stream(wire.into_iter()).unwrap();
        assert_eq!(update.validate(), Err(Status::InvalidRequestType));
        assert_eq!(update.to_le_stream().collect::<Vec<_>>(), wire);
    }
}
