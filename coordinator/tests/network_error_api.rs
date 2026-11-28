//! Compile the original exhaustive match as a downstream crate.

#![allow(
    unused_crate_dependencies,
    reason = "this integration test only uses the public coordinator API"
)]

use apis_saltans_coordinator::NetworkError;

#[test]
fn applications_can_still_match_network_errors_exhaustively() {
    fn is_terminal(error: NetworkError) -> bool {
        match error {
            NetworkError::Route(_) => false,
            NetworkError::HardwareEventStreamClosed => true,
        }
    }

    assert!(is_terminal(NetworkError::HardwareEventStreamClosed));
}
