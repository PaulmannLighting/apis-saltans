use std::task::{Context, Poll};

use log::warn;
use tokio::sync::mpsc::{self, Receiver, Sender};
use tokio::task::JoinSet;

use super::{UpdateError, UpdateResult};

#[cfg(test)]
mod tests;

const FIRST_ACCEPTANCE: u64 = 0;
const NEXT_ACCEPTANCE: u64 = 1;
const FAILURE_CAPACITY: usize = 1;

/// Pending replies and terminal outcomes for one offer.
pub(super) struct Operations {
    tasks: JoinSet<Option<FinishedOperation>>,
    acceptance: u64,
    failure: Receiver<UpdateError>,
    reporter: Sender<UpdateError>,
}

/// A finished task's outcome and the acceptance under which it ran.
struct FinishedOperation {
    acceptance: u64,
    outcome: OperationOutcome,
}

/// Effect of a completed reply on the active update.
pub(super) enum OperationOutcome {
    /// The update remains active.
    Continue,

    /// A successful or failed terminal update result.
    Complete(UpdateResult),
}

impl Default for Operations {
    fn default() -> Self {
        let (reporter, failure) = mpsc::channel(FAILURE_CAPACITY);
        Self {
            tasks: JoinSet::new(),
            acceptance: FIRST_ACCEPTANCE,
            failure,
            reporter,
        }
    }
}

impl Operations {
    /// Report driver-admission failure even if withdrawal aborts the task awaiting APS.
    pub(super) fn failure_reporter(&self) -> Sender<UpdateError> {
        self.reporter.clone()
    }

    /// Keep terminal failures across withdrawals and ignore successes from older acceptances.
    pub(super) fn poll_finished(&mut self, context: &mut Context<'_>) -> Poll<OperationOutcome> {
        if let Poll::Ready(Some(error)) = self.failure.poll_recv(context) {
            return Poll::Ready(OperationOutcome::Complete(Err(error)));
        }
        let outcome = match self.tasks.poll_join_next(context) {
            Poll::Ready(Some(Ok(Some(operation)))) => match operation.outcome {
                OperationOutcome::Complete(Ok(())) if operation.acceptance != self.acceptance => {
                    OperationOutcome::Continue
                }
                outcome => outcome,
            },
            Poll::Ready(Some(Err(error))) if !error.is_cancelled() => {
                warn!("OTA transfer operation failed: {error}");
                OperationOutcome::Complete(Err(UpdateError::TransferTask))
            }
            Poll::Ready(Some(_)) => OperationOutcome::Continue,
            Poll::Ready(None) | Poll::Pending => return Poll::Pending,
        };
        Poll::Ready(outcome)
    }

    /// Cancel outstanding work while retaining completed tasks for outcome collection.
    pub(super) fn withdraw(&mut self) {
        self.acceptance = self.acceptance.wrapping_add(NEXT_ACCEPTANCE);
        self.tasks.abort_all();
    }

    /// Track a reply under the acceptance that scheduled it.
    pub(super) fn spawn<T>(&mut self, operation: T)
    where
        T: Future<Output = OperationOutcome> + Send + 'static,
    {
        let acceptance = self.acceptance;
        crate::runtime::spawn_in(&mut self.tasks, async move {
            FinishedOperation {
                acceptance,
                outcome: operation.await,
            }
        });
    }
}
