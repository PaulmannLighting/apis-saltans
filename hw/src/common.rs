#![cfg(feature = "types")]

//! Common hardware abstraction types shared by drivers and coordinators.

pub use self::address_discovery::{
    AddressDiscovery, AddressDiscoveryCommand, AddressDiscoveryMode, AddressDiscoveryRequest,
    AssociatedDevice,
};
#[cfg(feature = "coordinator")]
pub use self::aps_session::{ApsAdmission, ApsReservation, ApsSession, ApsSessionGuard};
pub use self::backup::{
    BackupCapabilities, BackupCoverage, BackupError, BackupExtension, BackupSource, DeviceBackup,
    LinkKeyState, NETWORK_BACKUP_VERSION, NETWORK_KEY_LENGTH, NetworkBackup, NetworkKey,
    NetworkKeyState, NetworkParameters, RestoreFailureState, RestoreNetworkState, RestoreOptions,
    RestoreReport,
};
#[cfg(feature = "driver")]
pub use self::driver::{
    ActorBuilder, BackupDisabled, BackupEnabled, DelegatedNetworkUpdates, Driver,
    LegacyNetworkUpdates, NetworkDump, NetworkRestore, RegisteredNetworkUpdates,
};
pub use self::error::{Error, Operation, TransmissionError};
pub use self::event::{ApsdeEvent, DeviceEvent, Event, NetworkEvent, RouteError};
pub use self::message::{
    Channel, ChannelMask, FoundNetwork, NetworkDescriptor, ScanDuration, ScannedChannel,
};
pub use self::ncp_handle::{NcpHandle, WeakNcpHandle};
pub use self::network_update::{
    BasicNetworkUpdateMode, EnhancedNetworkUpdateMode, NetworkUpdateBands,
    NetworkUpdateCapabilities, NetworkUpdateCommand, NetworkUpdateOutcome, NetworkUpdateRejection,
    NetworkUpdateRequest, NetworkUpdateScan,
};
pub use self::zdp_operation_scope::ZdpOperationScope;

mod address_discovery;
#[cfg(feature = "coordinator")]
mod aps_session;
mod backup;
#[cfg(feature = "driver")]
mod driver;
mod error;
mod event;
pub mod message;
mod ncp_handle;
mod network_update;
mod zdp_operation_scope;
