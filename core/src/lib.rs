//! Shared Zigbee protocol value types.
//!
//! This crate contains the small domain types used across the `apis-saltans`
//! workspace: IEEE addresses, NWK short addresses, APS endpoints and
//! destinations, profile and cluster identifiers, node descriptors, ZCL value
//! types, TLVs, and protocol unit wrappers.
//!
//! Address-like values encode Zigbee invariants where practical. For example,
//! [`Endpoint`] separates the ZDO data endpoint, application endpoints, and the
//! broadcast endpoint, while endpoint conversion reports the reserved range. APIs that deserialize
//! raw protocol bytes can keep those bytes losslessly and expose fallible
//! getters when a reserved value must be reported to callers.

#![no_std]

#[cfg(feature = "alloc")]
extern crate alloc;

pub use self::byte_sized_vec::ByteSizedVec;
pub use self::cluster::{Cluster, ClusterSpecific, ParseClusterError};
pub use self::device::{Device, ParseDeviceError};
pub use self::direction::Direction;
pub use self::endpoint::{Application, Endpoint, ParseApplicationError, ParseEndpointError};
pub use self::full_address::FullAddress;
pub use self::group_id::GroupId;
pub use self::ieee_address::{Eui64, IeeeAddress};
pub use self::network_error::{AcknowledgementLayer, NetworkError};
pub use self::profile::{ParseProfileError, Profile, Profiled};
pub use self::short_id::ShortId;
pub use self::traits::{ExpectResponse, TypeId};

mod byte_sized_vec;
mod cluster;
pub mod constants;
#[macro_use]
mod macros;
mod device;
mod direction;
/// Zigbee endpoint domain types.
pub mod endpoint;
mod full_address;
mod group_id;
mod ieee_address;
mod network_error;
pub mod node;
mod profile;
/// Zigbee NWK short-address domain types.
pub mod short_id;
mod traits;
pub mod types;
pub mod units;
