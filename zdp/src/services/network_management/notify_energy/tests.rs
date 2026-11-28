use le_stream::ToLeStream;
use zb_core::types::ChannelsField;

use super::EnergyValueCountMismatch;
use crate::{Command, Frame, MgmtNwkEnhancedUpdateNotify, MgmtNwkUpdateNotify};

const CLUSTERS: [u16; 2] = [MgmtNwkUpdateNotify::ID, MgmtNwkEnhancedUpdateNotify::ID];
const EMPTY_ERROR: &[u8] = &[42, 0x80, 0, 0, 0, 0, 0, 0, 0, 0, 0];
const NONZERO_PAGE: &[u8] = &[42, 0, 0, 8, 0, 0x10, 1, 0, 0, 0, 1, 46];
const TOO_FEW_VALUES: &[u8] = &[42, 0, 0, 0x18, 0, 0, 1, 0, 0, 0, 1, 46];
const TOO_MANY_VALUES: &[u8] = &[42, 0, 0, 8, 0, 0, 1, 0, 0, 0, 2, 46, 47];
const TRUNCATED_VALUES: &[u8] = &[42, 0, 0, 0x18, 0, 0, 1, 0, 0, 0, 2, 46];
const SUCCESS: u8 = 0;

#[test]
fn notify_energy_count_matches_the_channel_bits() {
    for cluster in CLUSTERS {
        for bytes in [EMPTY_ERROR, NONZERO_PAGE] {
            let frame = Frame::<Command>::parse_with_cluster_id(cluster, bytes.iter().copied())
                .unwrap()
                .expect("well-formed scan report");
            assert!(frame.to_le_stream().eq(bytes.iter().copied()));
        }
        for bytes in [TOO_FEW_VALUES, TOO_MANY_VALUES, TRUNCATED_VALUES] {
            assert!(
                Frame::<Command>::parse_with_cluster_id(cluster, bytes.iter().copied())
                    .unwrap()
                    .is_none()
            );
        }
    }
}

#[test]
fn checked_constructors_reject_invalid_scan_reports() {
    let channels = (ChannelsField::SCAN_CHANNEL_11 | ChannelsField::SCAN_CHANNEL_12).bits();
    let expected = EnergyValueCountMismatch {
        expected: 2,
        actual: 0,
    };
    assert_eq!(
        MgmtNwkUpdateNotify::try_new(SUCCESS, channels, 0, 0, Default::default()),
        Err(expected)
    );
    assert_eq!(
        MgmtNwkEnhancedUpdateNotify::try_new(SUCCESS, channels, 0, 0, Default::default()),
        Err(expected)
    );
    assert_eq!(
        MgmtNwkUpdateNotify::new(SUCCESS, channels, 0, 0, Default::default()).validate(),
        Err(expected)
    );
}
