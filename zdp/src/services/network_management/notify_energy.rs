use le_stream::FromLeStream;
use zb_core::ByteSizedVec;
use zb_core::types::ChannelsField;

#[cfg(test)]
mod tests;

/// The scanned-channel bits and the returned energy measurements disagree.
#[derive(Clone, Copy, Debug, Eq, PartialEq, thiserror::Error)]
#[error("expected {expected} energy measurements, received {actual}")]
pub struct EnergyValueCountMismatch {
    /// Number of channels indicated as scanned, excluding the page bits.
    pub expected: u32,

    /// Number of energy values present in the notification.
    pub actual: usize,
}

#[derive(FromLeStream)]
pub(super) struct NotifyFields {
    pub(super) status: u8,
    pub(super) scanned_channels: u32,
    pub(super) total_transmissions: u16,
    pub(super) transmission_failures: u16,
    pub(super) energy_values: ByteSizedVec<u8>,
}

pub(super) fn validate_energy_count(
    scanned_channels: u32,
    actual: usize,
) -> Result<(), EnergyValueCountMismatch> {
    let expected = ChannelsField::from_bits_retain(scanned_channels)
        .channels()
        .bits()
        .count_ones();
    if usize::try_from(expected) == Ok(actual) {
        Ok(())
    } else {
        Err(EnergyValueCountMismatch { expected, actual })
    }
}
