use zb_core::node::Descriptor;
use zb_core::short_id::{Device, ShortId};
use zb_core::types::tlv::FragmentationParameters;
use zb_zdp::NodeDescReq;

use crate::Error;
use crate::api::Zdp;

/// Trait for reading ZDP node descriptor information.
pub trait Node {
    /// Read the node descriptor for a device.
    ///
    /// If `fragmentation` is `None`, the request advertises the local coordinator short address.
    ///
    /// # Errors
    ///
    /// Returns an [`Error`] if communication fails, the response is invalid, or the descriptor
    /// response carries a non-success status.
    fn descriptor(
        &self,
        device: Device,
        fragmentation: Option<FragmentationParameters>,
    ) -> impl Future<Output = Result<Descriptor, Error>> + Send;
}

impl<T> Node for T
where
    T: Zdp + Sync,
{
    async fn descriptor(
        &self,
        device: Device,
        fragmentation: Option<FragmentationParameters>,
    ) -> Result<Descriptor, Error> {
        let fragmentation = fragmentation.unwrap_or_else(|| {
            FragmentationParameters::new(ShortId::Coordinator.as_u16(), None, None)
        });

        let response = self
            .communicate(
                device,
                NodeDescReq::with_fragmentation(device.as_u16(), fragmentation),
            )
            .await?
            .await?;

        Ok(response.try_into()?)
    }
}
