use super::Driver;
use crate::{Error, NetworkUpdateOutcome, NetworkUpdateRequest};

/// A registered handler for basic or enhanced ZDP Network Updates delegated by the NCP.
pub trait DelegatedNetworkUpdates
where
    Self: Driver,
{
    /// Process the validated request using the local MAC and network state.
    /// See [`Driver::network_update`] for the processing and reporting contract.
    ///
    /// # Errors
    /// Returns an error if the operation is unavailable or fails on the hardware.
    fn handle_network_update(
        &mut self,
        request: NetworkUpdateRequest,
    ) -> impl Future<Output = Result<NetworkUpdateOutcome, Error>> + Send;
}

/// Marker using the legacy optional method on [`Driver`].
#[derive(Debug)]
pub struct LegacyNetworkUpdates;

/// Marker forwarding requests to the registered delegated handler.
#[derive(Debug)]
pub struct RegisteredNetworkUpdates;

/// Static dispatch selected when building the NCP actor.
pub trait NetworkUpdateDispatch<D>: Send {
    const REGISTERED: bool;

    fn handle(
        driver: &mut D,
        request: NetworkUpdateRequest,
    ) -> impl Future<Output = Result<NetworkUpdateOutcome, Error>> + Send;
}

impl<D> NetworkUpdateDispatch<D> for LegacyNetworkUpdates
where
    D: Driver,
{
    const REGISTERED: bool = false;

    async fn handle(
        driver: &mut D,
        request: NetworkUpdateRequest,
    ) -> Result<NetworkUpdateOutcome, Error> {
        driver.network_update(request).await
    }
}

impl<D> NetworkUpdateDispatch<D> for RegisteredNetworkUpdates
where
    D: DelegatedNetworkUpdates,
{
    const REGISTERED: bool = true;

    async fn handle(
        driver: &mut D,
        request: NetworkUpdateRequest,
    ) -> Result<NetworkUpdateOutcome, Error> {
        driver.handle_network_update(request).await
    }
}
