#[cfg(not(feature = "alloc"))]
use crate::constants::ZCL_VALUE_CAPACITY;

#[cfg(feature = "alloc")]
pub(super) type ValueBytes = alloc::vec::Vec<u8>;

#[cfg(not(feature = "alloc"))]
pub(super) type ValueBytes = heapless::Vec<u8, ZCL_VALUE_CAPACITY, u16>;

#[cfg_attr(
    feature = "alloc",
    expect(
        clippy::unnecessary_wraps,
        reason = "bounded storage can run out of space"
    )
)]
pub(super) fn push(buffer: &mut ValueBytes, byte: u8) -> Option<()> {
    #[cfg(feature = "alloc")]
    {
        buffer.push(byte);
        Some(())
    }
    #[cfg(not(feature = "alloc"))]
    {
        buffer.push(byte).ok()
    }
}
