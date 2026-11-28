use std::collections::BTreeMap;

use tokio::sync::oneshot::{Receiver, Sender, channel};
use zb_hw::TransmissionError;

use super::Token;
use crate::Error;

const INITIAL_GENERATION: u64 = 0;
const INITIAL_SEQUENCE: u8 = 0;
const TRANSACTION_SEQUENCE_COUNT: usize = 1_usize << u8::BITS;

type RegisteredResponse<K, T> = (u8, Token<K>, Receiver<Result<T, Error>>);

#[derive(Debug)]
struct Pending<T, M> {
    metadata: M,
    generation: u64,
    response: Sender<Result<T, Error>>,
}

/// Actor-owned protocol-response correlations and transaction sequences.
///
/// Each registry accepts only its protocol's key type `K`; key construction and
/// interpretation belong to the protocol actor. Metadata `M` remains attached
/// to the key through cancellation and quarantine.
#[derive(Debug)]
pub struct Registry<K, T, M = ()> {
    next_sequence: u8,
    next_generation: u64,
    pending: BTreeMap<K, Pending<T, M>>,
    quarantined: BTreeMap<K, (u64, M)>,
}

impl<K, T, M> Registry<K, T, M>
where
    K: Copy + Ord,
{
    /// Create an empty response registry.
    pub const fn new() -> Self {
        Self {
            next_sequence: INITIAL_SEQUENCE,
            next_generation: INITIAL_GENERATION,
            pending: BTreeMap::new(),
            quarantined: BTreeMap::new(),
        }
    }

    /// Register a transaction with metadata retained through quarantine.
    ///
    /// # Errors
    ///
    /// Returns key construction errors or sequence exhaustion.
    pub fn try_register_with_metadata<F>(
        &mut self,
        key_for_sequence: F,
        metadata: M,
    ) -> Result<RegisteredResponse<K, T>, Error>
    where
        F: Fn(u8) -> Result<K, Error>,
    {
        let (sequence, key) = self.allocate(&key_for_sequence)?;
        let token = Token::new(key, self.next_generation);
        self.next_generation = self.next_generation.wrapping_add(1);
        let (response, receiver) = channel();
        let pending = Pending {
            generation: token.generation(),
            metadata,
            response,
        };

        let previous = self.pending.insert(key, pending);
        debug_assert!(previous.is_none());

        Ok((sequence, token, receiver))
    }

    /// Return metadata for a pending or quarantined transaction.
    pub fn metadata(&self, key: K) -> Option<&M> {
        self.pending
            .get(&key)
            .map(|pending| &pending.metadata)
            .or_else(|| self.quarantined.get(&key).map(|(_, metadata)| metadata))
    }

    /// Allocate a sequence for a frame that does not expect a correlated response.
    ///
    /// The allocator skips identities used by tracked or quarantined requests, but does not retain
    /// the selected identity after returning it.
    pub fn allocate_untracked_sequence<F>(&mut self, key_for_sequence: F) -> Result<u8, Error>
    where
        F: Fn(u8) -> Option<K>,
    {
        for _ in 0..TRANSACTION_SEQUENCE_COUNT {
            let sequence = self.take_next_sequence();
            let Some(key) = key_for_sequence(sequence) else {
                return Ok(sequence);
            };
            if self.key_is_available(key) {
                return Ok(sequence);
            }
        }

        Err(Error::TransactionSequenceExhausted)
    }

    /// Complete a pending response and release its transaction identity.
    pub fn complete(&mut self, key: K, value: T) -> bool {
        self.complete_result(key, Ok(value))
    }

    /// Complete a pending transaction with a response or protocol error.
    pub fn complete_result(&mut self, key: K, result: Result<T, Error>) -> bool {
        let Some(pending) = self.pending.remove(&key) else {
            return false;
        };

        pending.response.send(result).unwrap_or_else(drop);
        true
    }

    /// Cancel a pending response and quarantine its identity for late-response handling.
    pub fn cancel(&mut self, token: Token<K>) -> bool {
        self.remove_and_quarantine(token).is_some()
    }

    /// Discard a correlation whose request was never handed to the hardware.
    pub fn discard(&mut self, token: Token<K>) {
        if self.pending_generation_matches(token) {
            self.pending.remove(&token.key());
        }
    }

    /// Consume a late response and release its quarantined transaction identity.
    pub fn release_quarantine(&mut self, key: K) -> bool {
        self.quarantined.remove(&key).is_some()
    }

    /// Release a quarantined identity after its bounded late-response grace period.
    pub fn expire_quarantine(&mut self, token: Token<K>) -> bool {
        let generation_matches = self
            .quarantined
            .get(&token.key())
            .is_some_and(|(generation, _)| *generation == token.generation());
        if generation_matches {
            self.quarantined.remove(&token.key());
        }
        generation_matches
    }

    /// Fail one pending response whose actor-owned timeout message arrived.
    pub fn timeout(&mut self, token: Token<K>) -> bool {
        let Some(response) = self.remove_and_quarantine(token) else {
            return false;
        };
        response
            .send(Err(Error::ProtocolResponseTimeout))
            .unwrap_or_else(drop);
        true
    }

    /// Fail every pending response and start a fresh network correlation epoch.
    pub fn network_down(&mut self, error: &TransmissionError) {
        self.fail_all(|| zb_hw::Error::from(error.clone()).into());
    }

    /// Fail every pending response at a network boundary while preserving selected identities.
    ///
    /// The preserved tokens identify background submissions that may reach the wire after the
    /// boundary. Matching identities remain quarantined so their late responses cannot complete a
    /// request from the new network epoch. All unrelated quarantine is released.
    pub fn network_down_preserving<I>(
        &mut self,
        error: &TransmissionError,
        tokens: I,
    ) -> Vec<Token<K>>
    where
        I: IntoIterator<Item = Token<K>>,
    {
        let protected: BTreeMap<_, _> = tokens
            .into_iter()
            .map(|token| (token.key(), token))
            .collect();
        let pending = std::mem::take(&mut self.pending);
        self.quarantined.clear();
        self.next_sequence = INITIAL_SEQUENCE;
        let mut preserved = Vec::new();

        for (key, pending) in pending {
            if let Some(token) = protected
                .get(&key)
                .copied()
                .filter(|token| token.generation() == pending.generation)
            {
                self.quarantined
                    .insert(key, (token.generation(), pending.metadata));
                preserved.push(token);
            }
            pending
                .response
                .send(Err(zb_hw::Error::from(error.clone()).into()))
                .unwrap_or_else(drop);
        }

        preserved
    }

    /// Fail every pending response because the hardware event source is unavailable.
    pub fn hardware_unavailable(&mut self) {
        self.fail_all(|| zb_hw::Error::ActorUnavailable.into());
    }

    fn fail_all<F>(&mut self, mut error: F)
    where
        F: FnMut() -> Error,
    {
        let pending = std::mem::take(&mut self.pending);
        self.quarantined.clear();
        self.next_sequence = INITIAL_SEQUENCE;

        for pending in pending.into_values() {
            pending.response.send(Err(error())).unwrap_or_else(drop);
        }
    }

    fn allocate<F>(&mut self, key_for_sequence: &F) -> Result<(u8, K), Error>
    where
        F: Fn(u8) -> Result<K, Error>,
    {
        for _ in 0..TRANSACTION_SEQUENCE_COUNT {
            let sequence = self.take_next_sequence();
            let key = key_for_sequence(sequence)?;
            if self.key_is_available(key) {
                return Ok((sequence, key));
            }
        }

        Err(Error::TransactionSequenceExhausted)
    }

    const fn take_next_sequence(&mut self) -> u8 {
        let sequence = self.next_sequence;
        self.next_sequence = self.next_sequence.wrapping_add(1);
        sequence
    }

    fn key_is_available(&self, key: K) -> bool {
        !self.pending.contains_key(&key) && !self.quarantined.contains_key(&key)
    }

    /// Move metadata into quarantine and return the pending response sender.
    fn remove_and_quarantine(&mut self, token: Token<K>) -> Option<Sender<Result<T, Error>>> {
        if !self.pending_generation_matches(token) {
            return None;
        }

        let pending = self.pending.remove(&token.key())?;
        let newly_quarantined = self
            .quarantined
            .insert(token.key(), (token.generation(), pending.metadata))
            .is_none();
        debug_assert!(newly_quarantined);
        Some(pending.response)
    }

    fn pending_generation_matches(&self, token: Token<K>) -> bool {
        self.pending
            .get(&token.key())
            .is_some_and(|pending| pending.generation == token.generation())
    }
}

#[cfg(test)]
impl<K, T> Registry<K, T>
where
    K: Copy + Ord,
{
    /// Register a response using an infallible key constructor.
    ///
    /// # Errors
    ///
    /// Returns an error when all transaction sequences are occupied.
    pub fn register<F>(&mut self, key_for_sequence: F) -> Result<RegisteredResponse<K, T>, Error>
    where
        F: Fn(u8) -> K,
    {
        self.try_register(|sequence| Ok(key_for_sequence(sequence)))
    }

    /// Register a response using a fallible key constructor.
    ///
    /// # Errors
    ///
    /// Returns key construction errors or sequence exhaustion.
    pub fn try_register<F>(
        &mut self,
        key_for_sequence: F,
    ) -> Result<RegisteredResponse<K, T>, Error>
    where
        F: Fn(u8) -> Result<K, Error>,
    {
        self.try_register_with_metadata(key_for_sequence, ())
    }
}

#[cfg(test)]
mod tests {
    use zb_hw::TransmissionError;

    use super::{Registry, TRANSACTION_SEQUENCE_COUNT};
    use crate::Error;

    const OTHER_SHORT_ID: u16 = 4;
    const SHORT_ID: u16 = 3;

    #[test]
    fn refuses_to_replace_any_pending_sequence() {
        let mut registry = Registry::<(u16, u8), ()>::new();
        let mut responses = Vec::new();

        for _ in 0..TRANSACTION_SEQUENCE_COUNT {
            let (_, _, response) = registry
                .register(key)
                .expect("all transaction sequences are initially available");
            responses.push(response);
        }

        assert!(matches!(
            registry.register(key),
            Err(Error::TransactionSequenceExhausted)
        ));
        assert_eq!(responses.len(), TRANSACTION_SEQUENCE_COUNT);
    }

    #[test]
    fn registration_propagates_key_construction_errors() {
        let mut registry = Registry::<(u16, u8), ()>::new();

        assert!(matches!(
            registry.try_register(|_| Err(Error::SendError)),
            Err(Error::SendError)
        ));
        assert!(registry.pending.is_empty());
    }

    #[test]
    fn completed_sequence_is_immediately_reallocated() {
        let mut registry = Registry::<(u16, u8), ()>::new();
        let (first_sequence, first_token, _response) = registry
            .register(key)
            .expect("transaction sequence is available");
        assert!(registry.complete(first_token.key(), ()));
        registry.next_sequence = first_sequence;

        let (second_sequence, _, _response) = registry
            .register(key)
            .expect("another transaction sequence is available");

        assert_eq!(second_sequence, first_sequence);
    }

    #[test]
    fn actor_expiration_returns_a_protocol_timeout() {
        let mut registry = Registry::<(u16, u8), ()>::new();
        let (sequence, token, response) = registry
            .register(key)
            .expect("transaction sequence is available");

        registry.timeout(token);

        assert!(matches!(
            response.blocking_recv(),
            Ok(Err(Error::ProtocolResponseTimeout))
        ));
        assert!(registry.quarantined.contains_key(&key(sequence)));
        assert!(registry.release_quarantine(key(sequence)));
        assert!(!registry.quarantined.contains_key(&key(sequence)));
    }

    #[test]
    fn owned_metadata_survives_cancellation_and_timeout() {
        const METADATA: &str = "response contract";

        for timeout in [false, true] {
            let mut registry = Registry::<(u16, u8), (), String>::new();
            let (_, token, response) = registry
                .try_register_with_metadata(|sequence| Ok(key(sequence)), METADATA.to_owned())
                .expect("transaction sequence is available");
            assert_eq!(
                registry.metadata(token.key()).map(String::as_str),
                Some(METADATA)
            );

            if timeout {
                assert!(registry.timeout(token));
                assert!(matches!(
                    response.blocking_recv(),
                    Ok(Err(Error::ProtocolResponseTimeout))
                ));
            } else {
                assert!(registry.cancel(token));
                assert!(response.blocking_recv().is_err());
            }

            assert!(!registry.pending.contains_key(&token.key()));
            assert_eq!(
                registry.metadata(token.key()).map(String::as_str),
                Some(METADATA)
            );
            assert!(registry.release_quarantine(token.key()));
            assert!(registry.metadata(token.key()).is_none());
        }
    }

    #[test]
    fn untracked_sequences_wrap_without_exhaustion() {
        let mut registry = Registry::<(u16, u8), ()>::new();
        let mut sequences = Vec::new();

        for _ in 0..TRANSACTION_SEQUENCE_COUNT * 2 {
            sequences.push(
                registry
                    .allocate_untracked_sequence(|sequence| Some(key(sequence)))
                    .expect("untracked transaction sequences remain available"),
            );
        }

        assert_eq!(sequences[0], sequences[TRANSACTION_SEQUENCE_COUNT]);
        assert!(registry.quarantined.is_empty());
    }

    #[test]
    fn untracked_allocation_skips_a_pending_identity() {
        let mut registry = Registry::<(u16, u8), ()>::new();
        let (pending_sequence, _token, _response) = registry
            .register(key)
            .expect("transaction sequence is available");
        registry.next_sequence = pending_sequence;

        let untracked_sequence = registry
            .allocate_untracked_sequence(|sequence| Some(key(sequence)))
            .expect("another transaction sequence is available");

        assert_ne!(untracked_sequence, pending_sequence);
    }

    #[test]
    fn network_boundary_releases_quarantined_identities() {
        let mut registry = Registry::<(u16, u8), ()>::new();
        let mut responses = Vec::new();
        for _ in 0..TRANSACTION_SEQUENCE_COUNT {
            let (_, token, response) = registry
                .register(key)
                .expect("all transaction sequences are initially available");
            assert!(registry.cancel(token));
            responses.push(response);
        }
        assert!(matches!(
            registry.register(key),
            Err(Error::TransactionSequenceExhausted)
        ));

        registry.network_down(&TransmissionError::NoRoute);

        assert_eq!(
            registry
                .allocate_untracked_sequence(|sequence| Some(key(sequence)))
                .expect("network boundary starts a fresh correlation epoch"),
            u8::MIN
        );
        assert_eq!(responses.len(), TRANSACTION_SEQUENCE_COUNT);
    }

    #[test]
    fn protected_network_boundary_retains_only_selected_identities() {
        const METADATA: &str = "preserved contract";
        let mut registry = Registry::<(u16, u8), (), String>::new();
        let (preserved_sequence, token, preserved_response) = registry
            .try_register_with_metadata(|sequence| Ok(key(sequence)), METADATA.to_owned())
            .expect("transaction sequence is available");
        let (_, _, pending_response) = registry
            .try_register_with_metadata(|sequence| Ok(key(sequence)), METADATA.to_owned())
            .expect("another transaction sequence is available");
        let (released_sequence, released_token, _released_response) = registry
            .try_register_with_metadata(|sequence| Ok(key(sequence)), METADATA.to_owned())
            .expect("a third transaction sequence is available");
        assert!(registry.cancel(released_token));

        let preserved = registry.network_down_preserving(&TransmissionError::NoRoute, [token]);

        assert_eq!(preserved, [token]);
        assert_eq!(
            registry.metadata(token.key()).map(String::as_str),
            Some(METADATA)
        );
        assert!(registry.quarantined.contains_key(&key(preserved_sequence)));
        assert!(!registry.quarantined.contains_key(&key(released_sequence)));
        assert!(matches!(
            preserved_response.blocking_recv(),
            Ok(Err(Error::Hardware(zb_hw::Error::Transmission(
                TransmissionError::NoRoute
            ))))
        ));
        assert!(matches!(
            pending_response.blocking_recv(),
            Ok(Err(Error::Hardware(zb_hw::Error::Transmission(
                TransmissionError::NoRoute
            ))))
        ));
        registry.next_sequence = preserved_sequence;
        assert_ne!(
            registry
                .allocate_untracked_sequence(|sequence| Some(key(sequence)))
                .expect("a non-quarantined sequence remains available"),
            preserved_sequence
        );
    }

    #[test]
    fn network_failure_resolves_every_pending_response() {
        let mut registry = Registry::<(u16, u8), ()>::new();
        let (_, first_token, first_response) = registry
            .register(key)
            .expect("transaction sequence is available");
        let (_, _, second_response) = registry
            .register(key)
            .expect("transaction sequence is available");
        registry.cancel(first_token);

        registry.network_down(&TransmissionError::NoRoute);

        assert!(first_response.blocking_recv().is_err());
        assert!(matches!(
            second_response.blocking_recv(),
            Ok(Err(Error::Hardware(zb_hw::Error::Transmission(
                TransmissionError::NoRoute
            ))))
        ));
        assert!(registry.quarantined.is_empty());
    }

    #[test]
    fn hardware_unavailability_resolves_every_pending_response() {
        let mut registry = Registry::<(u16, u8), ()>::new();
        let (_, first_token, first_response) = registry
            .register(key)
            .expect("transaction sequence is available");
        let (_, _, second_response) = registry
            .register(key)
            .expect("transaction sequence is available");
        registry.cancel(first_token);

        registry.hardware_unavailable();

        assert!(first_response.blocking_recv().is_err());
        assert!(matches!(
            second_response.blocking_recv(),
            Ok(Err(Error::Hardware(zb_hw::Error::ActorUnavailable)))
        ));
        assert!(registry.quarantined.is_empty());
    }

    #[test]
    fn stale_lifecycle_token_does_not_remove_reused_transaction() {
        let mut registry = Registry::<(u16, u8), ()>::new();
        let (sequence, stale_token, stale_response) = registry
            .register(key)
            .expect("transaction sequence is available");
        assert!(registry.complete(stale_token.key(), ()));
        assert!(matches!(stale_response.blocking_recv(), Ok(Ok(()))));
        registry.next_sequence = sequence;
        let (_, current_token, mut current_response) = registry
            .register(key)
            .expect("transaction sequence can be reused after completion");

        registry.cancel(stale_token);
        registry.timeout(stale_token);

        assert!(registry.pending.contains_key(&current_token.key()));
        assert!(current_response.try_recv().is_err());
    }

    #[test]
    fn stale_quarantine_timeout_does_not_release_a_newer_generation() {
        let mut registry = Registry::<(u16, u8), ()>::new();
        let (sequence, stale_token, _response) = registry
            .register(key)
            .expect("transaction sequence is available");
        assert!(registry.cancel(stale_token));
        assert!(registry.expire_quarantine(stale_token));

        registry.next_sequence = sequence;
        let (_, current_token, _response) = registry
            .register(key)
            .expect("transaction sequence can be reused after quarantine expiry");
        assert!(registry.cancel(current_token));

        assert!(!registry.expire_quarantine(stale_token));
        assert!(registry.quarantined.contains_key(&current_token.key()));
        assert!(registry.expire_quarantine(current_token));
    }

    #[test]
    fn discarded_unsent_transaction_is_not_quarantined() {
        let mut registry = Registry::<(u16, u8), ()>::new();
        let (sequence, token, response) = registry
            .register(key)
            .expect("transaction sequence is available");

        registry.discard(token);
        registry.next_sequence = sequence;

        assert!(response.blocking_recv().is_err());
        assert_eq!(
            registry
                .register(key)
                .expect("unsent transaction identity is immediately reusable")
                .0,
            sequence
        );
    }

    #[test]
    fn quarantine_is_scoped_to_the_complete_correlation_key() {
        let mut registry = Registry::<(u16, u8), ()>::new();
        let (sequence, token, _response) = registry
            .register(key)
            .expect("transaction sequence is available");
        registry.cancel(token);
        registry.next_sequence = sequence;

        let (reused_sequence, _, _response) = registry
            .register(|sequence| (OTHER_SHORT_ID, sequence))
            .expect("another correlation domain can reuse the sequence");

        assert_eq!(reused_sequence, sequence);
    }

    fn key(sequence: u8) -> (u16, u8) {
        (SHORT_ID, sequence)
    }
}
