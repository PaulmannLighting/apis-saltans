//! Owned storage for ZDP commands.

use alloc::boxed::Box;
use alloc::vec;
use alloc::vec::Vec;

use zb_core::types::tlv::{Local, Tlv};

#[cfg(test)]
mod tests;

/// Boxed command payload.
pub type Owned<T> = Box<T>;
/// Unprefixed TLV vector.
pub type Tlvs<L = Local> = Vec<Tlv<L>>;
/// Unprefixed owned TLV slice.
pub type TlvSlice = Box<[Tlv]>;
/// Owned associated network addresses.
pub type Addresses = Box<[u16]>;
/// Owned cluster IDs returned by a descriptor.
pub type ClusterIds = Box<[u16]>;

#[expect(
    clippy::boxed_local,
    reason = "consume the existing boxed public API without cloning"
)]
pub(crate) fn unpack<T>(value: Owned<T>) -> T {
    *value
}

pub(crate) fn single_tlv(tlv: Tlv) -> Tlvs {
    vec![tlv]
}

/// A storage capacity error retained for compatibility.
#[derive(Clone, Copy, Debug, Eq, PartialEq, thiserror::Error)]
#[error("ZDP collection capacity exceeded: {capacity} elements")]
pub struct CapacityError {
    /// The capacity of the collection that reported the error.
    pub capacity: usize,
}

#[cfg(test)]
pub(crate) fn own<T>(value: T) -> Owned<T> {
    Box::new(value)
}
