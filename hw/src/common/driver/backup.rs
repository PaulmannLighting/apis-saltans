//! Optional core network backup dispatch and actor construction.

use std::marker::PhantomData;
use std::num::NonZeroUsize;

use super::network_updates::NetworkUpdateDispatch;
use super::{
    DelegatedNetworkUpdates, Driver, LegacyNetworkUpdates, RegisteredNetworkUpdates, serve,
};
use crate::{
    Error, NcpHandle, NetworkBackup, NetworkUpdateCapabilities, Operation, RestoreOptions,
    RestoreReport,
};

/// Optional consistent export of all core network state.
///
/// Implementations must synchronize with autonomous NCP activity. Include required security,
/// Trust Center policies, child records, and stack-specific state in the snapshot or its required
/// extensions. If complete export is impossible, fail rather than returning a partial backup.
pub trait NetworkDump
where
    Self: Driver,
{
    /// Capture the coordinator's network identity and available security state.
    ///
    /// # Errors
    /// Returns an error if capture at the supported coverage fails.
    fn dump_network(&mut self) -> impl Future<Output = Result<NetworkBackup, Error>> + Send;
}

/// Optional restoration of a coordinator's core network state.
///
/// The actor prepares normalized counters, validates the target, then applies the prepared backup.
/// Direct callers of this trait must perform those same steps. Complete restores keep the
/// hardware network stopped. Recovery from a rejoin backup can form a running network when
/// explicitly enabled with [`RestoreOptions::allow_rejoin`].
pub trait NetworkRestore
where
    Self: Driver,
{
    /// Validate a prepared snapshot against an offline target, without mutating network storage.
    ///
    /// Check stopped state, IEEE-address restoration, key import, capacity, all required extensions,
    /// firmware compatibility, and extension counter advancement before the first write. Do not
    /// silently ignore unknown extensions. Counters in `backup` are already advanced; `options`
    /// describes the requested advances for opaque extension counters only.
    ///
    /// # Errors
    /// Returns a backup incompatibility, invalid-state, or backend read error before mutation.
    fn validate_restore(
        &mut self,
        backup: &NetworkBackup,
        options: RestoreOptions,
    ) -> impl Future<Output = Result<(), Error>> + Send;

    /// Apply a validated snapshot and verify the state covered by the restore.
    ///
    /// Normalized counters are already advanced and must not be advanced again. Prevent external
    /// state changes between validation and writing. Complete restores persist and read back all
    /// core state while stopped. A rejoin restore may form the network and verify live state.
    /// On hardware failure return `BackupError::RestoreFailed` with the mutation boundary and backend
    /// diagnostics. Actor task termination may interrupt recovery; dropping the caller's response
    /// receiver leaves the actor free to finish.
    ///
    /// # Errors
    /// Returns a restore failure identifying whether persistent state may have changed.
    fn restore_network(
        &mut self,
        backup: NetworkBackup,
        options: RestoreOptions,
    ) -> impl Future<Output = Result<RestoreReport, Error>> + Send;
}

/// Zero-sized marker for an unregistered optional operation.
#[derive(Debug)]
pub struct BackupDisabled;

/// Zero-sized marker forwarding an optional operation to its driver trait.
#[derive(Debug)]
pub struct BackupEnabled;

/// Builds a single driver actor with independently registered optional operations.
///
/// Existing `Driver::into_actor` is equivalent to building with both operations disabled.
///
/// ```
/// use std::num::NonZeroUsize;
///
/// use apis_saltans_hw::{Driver, NetworkDump, NetworkRestore};
///
/// fn start<D>(driver: D, capacity: NonZeroUsize)
/// where
///     D: Driver + NetworkDump + NetworkRestore,
/// {
///     let (handle, actor) = driver.actor_builder(capacity)
///         .with_network_dump()
///         .with_network_restore()
///         .build();
///     tokio::spawn(actor);
///     // Pass handle to coordinator startup or maintenance code.
///     drop(handle);
/// }
/// ```
#[must_use = "build the actor and continuously poll its driving future"]
#[derive(Debug)]
pub struct ActorBuilder<
    D,
    Dump = BackupDisabled,
    Restore = BackupDisabled,
    Updates = LegacyNetworkUpdates,
> {
    driver: D,
    capacity: NonZeroUsize,
    policies: PhantomData<(Dump, Restore, Updates)>,
}

impl<D> ActorBuilder<D>
where
    D: Driver,
{
    pub(super) const fn new(driver: D, capacity: NonZeroUsize) -> Self {
        Self {
            driver,
            capacity,
            policies: PhantomData,
        }
    }
}

impl<D, Dump, Restore, Updates> ActorBuilder<D, Dump, Restore, Updates> {
    /// Register core network export. Requires the driver's optional dump trait.
    pub fn with_network_dump(self) -> ActorBuilder<D, BackupEnabled, Restore, Updates>
    where
        D: NetworkDump,
    {
        ActorBuilder {
            driver: self.driver,
            capacity: self.capacity,
            policies: PhantomData,
        }
    }

    /// Register network restoration. Requires the driver's optional restore trait.
    pub fn with_network_restore(self) -> ActorBuilder<D, Dump, BackupEnabled, Updates>
    where
        D: NetworkRestore,
    {
        ActorBuilder {
            driver: self.driver,
            capacity: self.capacity,
            policies: PhantomData,
        }
    }

    /// Register a typed handler for requests delegated by the NCP.
    pub fn with_delegated_network_updates(
        self,
    ) -> ActorBuilder<D, Dump, Restore, RegisteredNetworkUpdates>
    where
        D: DelegatedNetworkUpdates,
    {
        ActorBuilder {
            driver: self.driver,
            capacity: self.capacity,
            policies: PhantomData,
        }
    }
}

impl<D, Dump, Restore, Updates> ActorBuilder<D, Dump, Restore, Updates>
where
    D: Driver,
    Dump: DumpDispatch<D>,
    Restore: RestoreDispatch<D>,
    Updates: NetworkUpdateDispatch<D>,
{
    /// Return the opaque handle and unspawned future owning this driver.
    /// The future resolves with the driver when every strong handle has been dropped.
    pub fn build(self) -> (NcpHandle, impl Future<Output = D> + Send) {
        let (handle, receiver) = NcpHandle::channel(
            self.capacity,
            self.driver.address_discovery_mode(),
            NetworkUpdateCapabilities {
                bands: self.driver.network_update_bands(),
                basic: self.driver.basic_network_update_mode(),
                enhanced: self.driver.enhanced_network_update_mode(),
                delegated_handler_registered: Updates::REGISTERED,
            },
        );
        (
            handle,
            serve::<D, Dump, Restore, Updates>(self.driver, receiver),
        )
    }
}

// Public within this private module so public builder bounds are usable without exposing custom
// dispatch implementations. Only the two marker types above can be named through the crate API.
/// Internal static dump dispatch selected by actor construction.
pub trait DumpDispatch<D>: Send {
    const ENABLED: bool;
    fn dump(driver: &mut D) -> impl Future<Output = Result<NetworkBackup, Error>> + Send;
}

#[expect(
    clippy::unused_async_trait_impl,
    reason = "trait implementations use async fn consistently"
)]
impl<D> DumpDispatch<D> for BackupDisabled
where
    D: Driver,
{
    const ENABLED: bool = false;
    async fn dump(_driver: &mut D) -> Result<NetworkBackup, Error> {
        Err(Error::Unsupported(Operation::DumpNetwork))
    }
}

impl<D> DumpDispatch<D> for BackupEnabled
where
    D: NetworkDump,
{
    const ENABLED: bool = true;
    async fn dump(driver: &mut D) -> Result<NetworkBackup, Error> {
        let backup = driver.dump_network().await?;
        backup.validate()?;
        Ok(backup)
    }
}

/// Internal static restore dispatch selected by actor construction.
pub trait RestoreDispatch<D>: Send {
    const ENABLED: bool;
    fn restore(
        driver: &mut D,
        backup: NetworkBackup,
        options: RestoreOptions,
    ) -> impl Future<Output = Result<RestoreReport, Error>> + Send;
}

#[expect(
    clippy::unused_async_trait_impl,
    reason = "trait implementations use async fn consistently"
)]
impl<D> RestoreDispatch<D> for BackupDisabled
where
    D: Driver,
{
    const ENABLED: bool = false;
    async fn restore(
        _driver: &mut D,
        _backup: NetworkBackup,
        _options: RestoreOptions,
    ) -> Result<RestoreReport, Error> {
        Err(Error::Unsupported(Operation::RestoreNetwork))
    }
}

impl<D> RestoreDispatch<D> for BackupEnabled
where
    D: NetworkRestore,
{
    const ENABLED: bool = true;
    async fn restore(
        driver: &mut D,
        backup: NetworkBackup,
        options: RestoreOptions,
    ) -> Result<RestoreReport, Error> {
        backup.validate()?;
        let prepared = backup.prepare_restore(options)?;
        driver.validate_restore(&prepared, options).await?;
        driver.restore_network(prepared, options).await
    }
}
