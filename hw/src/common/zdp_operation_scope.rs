use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

/// Lifetime of delegated ZDP work across the coordinator and NCP actor.
#[derive(Clone, Debug, Default)]
pub struct ZdpOperationScope {
    revoked: Arc<AtomicBool>,
}

impl ZdpOperationScope {
    /// Revoke this scope and all its clones at a network or shutdown boundary.
    pub fn revoke(&self) {
        self.revoked.store(true, Ordering::SeqCst);
    }

    /// Return whether this scope has been revoked.
    #[must_use]
    pub fn is_revoked(&self) -> bool {
        self.revoked.load(Ordering::SeqCst)
    }
}
