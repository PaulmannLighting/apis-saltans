use core::fmt::{Display, Formatter};
use core::iter::Chain;

use le_stream::{FromLeStream, ToLeStream};
use repr_discriminant::ReprDiscriminant;

const CHANNEL_CHANGE: u8 = 0xfe;
const ATTRIBUTE_CHANGE: u8 = 0xff;
const MAX_SCAN_COUNT: u8 = 1;
const SCAN_HEADER_LENGTH: usize = 2;

/// Scan Duration enumeration.
///
/// For `Zero` to `Five`, the duration is calculated as `<const> * (2^n)` symbols.
#[derive(Clone, Copy, Debug, Eq, PartialEq, Hash, ReprDiscriminant)]
#[repr(u8)]
pub enum ScanDuration {
    /// Scan duration of `<const> * (2^0)` symbols.
    Zero {
        /// Perform an energy scan if `true`.
        energy_scan: bool,
    } = 0x00,

    /// Scan duration of `<const> * (2^1)` symbols.
    One {
        /// Perform an energy scan if `true`.
        energy_scan: bool,
    } = 0x01,

    /// Scan duration of `<const> * (2^2)` symbols.
    Two {
        /// Perform an energy scan if `true`.
        energy_scan: bool,
    } = 0x02,

    /// Scan duration of `<const> * (2^3)` symbols.
    Three {
        /// Perform an energy scan if `true`.
        energy_scan: bool,
    } = 0x03,

    /// Scan duration of `<const> * (2^4)` symbols.
    Four {
        /// Perform an energy scan if `true`.
        energy_scan: bool,
    } = 0x04,

    /// Scan duration of `<const> * (2^5)` symbols.
    Five {
        /// Perform an energy scan if `true`.
        energy_scan: bool,
    } = 0x05,

    /// Channel change request.
    ChannelChange {
        /// Network update ID.
        nwk_update_id: u8,
    } = CHANNEL_CHANGE,

    /// `aps_channel_mask_list` and `nwk_manager_addr` attribute change request.
    AttributeChange {
        /// Network update ID.
        nwk_update_id: u8,
        /// Network manager address.
        nwk_manager_addr: u16,
    } = ATTRIBUTE_CHANGE,
}

impl ScanDuration {
    /// Check whether this duration requests an energy scan.
    #[must_use]
    pub const fn is_scan(self) -> bool {
        !matches!(
            self,
            Self::ChannelChange { .. } | Self::AttributeChange { .. }
        )
    }
}

impl FromLeStream for ScanDuration {
    fn from_le_stream<I>(mut bytes: I) -> Option<Self>
    where
        I: Iterator<Item = u8>,
    {
        let duration = bytes.next()?;
        let count_or_update_id = bytes.next()?;
        let energy_scan = count_or_update_id == MAX_SCAN_COUNT;
        if duration < CHANNEL_CHANGE && count_or_update_id > MAX_SCAN_COUNT {
            return None;
        }
        match duration {
            0 => Some(Self::Zero { energy_scan }),
            1 => Some(Self::One { energy_scan }),
            2 => Some(Self::Two { energy_scan }),
            3 => Some(Self::Three { energy_scan }),
            4 => Some(Self::Four { energy_scan }),
            5 => Some(Self::Five { energy_scan }),
            CHANNEL_CHANGE => Some(Self::ChannelChange {
                nwk_update_id: count_or_update_id,
            }),
            ATTRIBUTE_CHANGE => Some(Self::AttributeChange {
                nwk_update_id: count_or_update_id,
                nwk_manager_addr: u16::from_le_stream(&mut bytes)?,
            }),
            _ => None,
        }
    }
}

impl ToLeStream for ScanDuration {
    type Iter =
        Chain<core::array::IntoIter<u8, SCAN_HEADER_LENGTH>, <Option<u16> as ToLeStream>::Iter>;

    fn to_le_stream(self) -> Self::Iter {
        let (count_or_update_id, manager) = match self {
            Self::Zero { energy_scan }
            | Self::One { energy_scan }
            | Self::Two { energy_scan }
            | Self::Three { energy_scan }
            | Self::Four { energy_scan }
            | Self::Five { energy_scan } => (u8::from(energy_scan), None),
            Self::ChannelChange { nwk_update_id } => (nwk_update_id, None),
            Self::AttributeChange {
                nwk_update_id,
                nwk_manager_addr,
            } => (nwk_update_id, Some(nwk_manager_addr)),
        };
        [self.discriminant(), count_or_update_id]
            .into_iter()
            .chain(manager.to_le_stream())
    }
}

impl Display for ScanDuration {
    fn fmt(&self, f: &mut Formatter<'_>) -> core::fmt::Result {
        match self {
            Self::Zero { energy_scan } => {
                write!(f, "Zero {{ energy_scan: {energy_scan} }}")
            }
            Self::One { energy_scan } => {
                write!(f, "One {{ energy_scan: {energy_scan} }}")
            }
            Self::Two { energy_scan } => {
                write!(f, "Two {{ energy_scan: {energy_scan} }}")
            }
            Self::Three { energy_scan } => {
                write!(f, "Three {{ energy_scan: {energy_scan} }}")
            }
            Self::Four { energy_scan } => {
                write!(f, "Four {{ energy_scan: {energy_scan} }}")
            }
            Self::Five { energy_scan } => {
                write!(f, "Five {{ energy_scan: {energy_scan} }}")
            }
            Self::ChannelChange { nwk_update_id } => {
                write!(f, "ChannelChange {{ nwk_update_id: {nwk_update_id:#04X} }}")
            }
            Self::AttributeChange {
                nwk_update_id,
                nwk_manager_addr,
            } => {
                write!(
                    f,
                    "AttributeChange {{ nwk_update_id: {nwk_update_id:#04X}, nwk_manager_addr: {nwk_manager_addr:#06X} }}"
                )
            }
        }
    }
}
