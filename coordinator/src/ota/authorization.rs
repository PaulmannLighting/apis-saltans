use std::fmt::{self, Debug, Formatter};
use std::sync::{Arc, Mutex};

use tokio::sync::mpsc::Sender;
use tokio::sync::oneshot;
use zb_hw::ApsAdmission;
use zb_zcl::ota_upgrade::QueryNextImageRequest;

use super::image::ImageTransfer;
use super::{Request, UpdateError, UpdateResult, receive_transmission_result, zcl};

/// The destination task owns acceptance. Dropping it invalidates all outstanding replies.
pub(super) struct Acceptance(pub(super) Arc<Grant>);

impl Acceptance {
    pub(super) fn new(
        image: ImageTransfer,
        query: QueryNextImageRequest,
        failure: Sender<UpdateError>,
    ) -> Self {
        Self(Arc::new(Grant {
            image,
            query,
            valid: Mutex::new(true),
            failure,
        }))
    }
}

impl Drop for Acceptance {
    fn drop(&mut self) {
        *self.0.valid.lock().expect("OTA grant lock poisoned") = false;
    }
}

/// Evidence for one acceptance, shared with operations reading or waiting to send.
pub(super) struct Grant {
    pub(super) image: ImageTransfer,
    query: QueryNextImageRequest,
    valid: Mutex<bool>,
    failure: Sender<UpdateError>,
}

impl Debug for Grant {
    fn fmt(&self, formatter: &mut Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("Grant")
            .field("query", &self.query)
            .finish_non_exhaustive()
    }
}

impl ApsAdmission for Grant {
    fn permits_transmission(&self) -> bool {
        self.while_valid(true, || ()).is_some()
    }
}

impl Grant {
    /// Latch a policy rejection and serialize submission with withdrawal of this grant.
    fn while_valid<F, T>(&self, submitting: bool, action: F) -> Option<T>
    where
        F: FnOnce() -> T,
    {
        let permitted = self.image.permits_query(&self.query);
        let mut valid = self.valid.lock().expect("OTA grant lock poisoned");
        if *valid && !permitted {
            *valid = false;
            if submitting {
                // Both queues may outlive the task awaiting the transmission result.
                let _result = self.failure.try_send(UpdateError::AuthorizationRevoked);
            }
        }
        valid.then(action)
    }

    /// Whether a fresh discovery can continue using this acceptance.
    pub(super) fn matches(&self, query: &QueryNextImageRequest) -> bool {
        &self.query == query && *self.valid.lock().expect("OTA grant lock poisoned")
    }

    pub(super) fn is_valid(&self) -> bool {
        self.while_valid(false, || ()).is_some()
    }

    /// Check the live policy after queue capacity is available, then submit synchronously.
    pub(super) async fn reply(
        self: &Arc<Self>,
        zcl: &Sender<zcl::Message>,
        sequence_number: u8,
        request: Request,
    ) -> UpdateResult {
        let slot = zcl.reserve().await.map_err(|_| UpdateError::Transmission)?;
        let (response, result) = oneshot::channel();
        self.while_valid(true, || {
            slot.send(zcl::Message::Reply {
                admission: Some(self.clone()),
                sequence_number,
                request,
                response,
            });
        })
        .ok_or(UpdateError::AuthorizationRevoked)?;
        receive_transmission_result(result).await
    }
}
