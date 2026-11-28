//! Common constants.

use const_env::env_item;

use crate::types::Uint8;

/// Number of deciseconds per millisecond.
pub const DECI_SECONDS_PER_MILLISECOND: u64 = 100;

/// Maximum size of a byte-sized array.
pub const U8_CAPACITY: usize = Uint8::MAX.into_inner() as usize;

/// Storage in bytes for a long string or collection when allocation is disabled.
/// Override this bound at build time with `ZIGBEE_ZCL_VALUE_CAPACITY`.
#[env_item("ZIGBEE_ZCL_VALUE_CAPACITY")]
pub const ZCL_VALUE_CAPACITY: usize = 1024;

#[cfg(not(feature = "alloc"))]
const _: () = assert!(
    ZCL_VALUE_CAPACITY > 0 && ZCL_VALUE_CAPACITY <= u16::MAX as usize,
    "ZCL value capacity must be in 1..=65535"
);
