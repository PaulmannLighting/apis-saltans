use std::future::{pending, poll_fn};
use std::time::Duration;

use tokio::runtime::Builder;
use tokio::sync::oneshot;
use tokio::time::timeout;

use super::{OperationOutcome, Operations, UpdateError};

const DEADLINE: Duration = Duration::from_secs(1);

#[test]
fn withdrawal_preserves_ready_failures_and_discards_stale_successes() {
    Builder::new_current_thread().enable_time().build().unwrap().block_on(async {
        for result in [Err(UpdateError::AuthorizationRevoked), Err(UpdateError::ImageTransfer), Ok(())] {
            let mut operations = Operations::default();
            let (finished, completed) = oneshot::channel();
            operations.spawn(async move {
                finished.send(()).unwrap();
                OperationOutcome::Complete(result)
            });
            // On this single-threaded runtime the task returns its result before we run again.
            completed.await.unwrap();
            operations.withdraw();
            let outcome = timeout(DEADLINE, poll_fn(|cx| operations.poll_finished(cx))).await.unwrap();
            match result {
                Err(expected) => assert!(matches!(outcome, OperationOutcome::Complete(Err(actual)) if actual == expected)),
                Ok(()) => assert!(matches!(outcome, OperationOutcome::Continue)),
            }
        }
    });
}

#[test]
fn pending_tasks_are_aborted_and_panics_remain_terminal() {
    Builder::new_current_thread()
        .enable_time()
        .build()
        .unwrap()
        .block_on(async {
            let mut operations = Operations::default();
            operations.spawn(pending());
            operations.withdraw();
            assert!(matches!(
                timeout(DEADLINE, poll_fn(|cx| operations.poll_finished(cx)))
                    .await
                    .unwrap(),
                OperationOutcome::Continue
            ));
            operations.spawn(async { panic!("failed transfer operation") });
            assert!(matches!(
                timeout(DEADLINE, poll_fn(|cx| operations.poll_finished(cx)))
                    .await
                    .unwrap(),
                OperationOutcome::Complete(Err(UpdateError::TransferTask))
            ));
        });
}
