//! APS counter ownership shared by successive coordinators on one NCP.

use std::collections::BTreeMap;
use std::fmt::Debug;
#[cfg(feature = "driver")]
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::sync::{Arc, Mutex, MutexGuard};

use crate::Error;
#[cfg(feature = "driver")]
use crate::ZdpOperationScope;

/// Exclusive ownership of the managed APS session until runtime cleanup finishes.
#[derive(Debug)]
pub struct ApsSessionGuard(ApsSession);

/// A coordinator session's access to the NCP's APS counter reservations.
#[derive(Clone, Debug)]
pub struct ApsSession {
    sessions: ApsSessions,
    id: u64,
}

/// A live eligibility check for one managed APS submission.
pub trait ApsAdmission
where
    Self: Debug + Send + Sync,
{
    /// Return whether the frame may enter the driver now. This synchronous check must be quick.
    fn permits_transmission(&self) -> bool;
}

/// A counter reserved for one managed APS submission.
#[derive(Debug)]
pub struct ApsReservation {
    admission: Option<Arc<dyn ApsAdmission>>,
    session: ApsSession,
    counter: u8,
    generation: u64,
}

#[derive(Clone, Debug, Default)]
pub(super) struct ApsSessions(Arc<Mutex<State>>);

#[derive(Debug, Default)]
struct State {
    next_id: u64,
    active: Option<Active>,
    slots: BTreeMap<u8, Slot>,
}

#[derive(Debug)]
struct Active {
    id: u64,
    admitting: bool,
}

#[derive(Debug)]
struct Slot {
    owner: u64,
    generation: u64,
    acknowledged: bool,
    phase: Phase,
}

#[derive(Clone, Copy, Debug)]
#[cfg_attr(not(feature = "driver"), allow(dead_code))]
enum Phase {
    Queued,

    Submitting { confirmed: bool },

    AwaitingConfirmation,
}

impl ApsSessions {
    pub(crate) fn claim(&self) -> Result<ApsSessionGuard, Error> {
        let mut state = self.lock();
        if state.active.is_some() {
            return Err(Error::ApsSessionInUse);
        }
        let id = state.next_id;
        state.next_id = id.wrapping_add(1);
        state.active = Some(Active {
            id,
            admitting: true,
        });
        drop(state);
        Ok(ApsSessionGuard(ApsSession {
            sessions: self.clone(),
            id,
        }))
    }

    fn lock(&self) -> MutexGuard<'_, State> {
        self.0.lock().expect("APS session state remains available")
    }

    pub(crate) fn owns(&self, reservation: &ApsReservation) -> bool {
        Arc::ptr_eq(&self.0, &reservation.session.sessions.0)
    }
}

impl ApsSessionGuard {
    /// Obtain a session handle that cannot extend the exclusive ownership.
    #[must_use]
    pub fn session(&self) -> ApsSession {
        self.0.clone()
    }
}

impl Drop for ApsSessionGuard {
    fn drop(&mut self) {
        self.0.sessions.lock().active = None;
    }
}

impl State {
    fn admits(&self, id: u64) -> bool {
        self.active
            .as_ref()
            .is_some_and(|active| active.id == id && active.admitting)
    }
}

impl ApsSession {
    /// Stop admitting new submissions while the runtime cleans up its tasks.
    pub fn revoke(&self) {
        if let Some(active) = self
            .sessions
            .lock()
            .active
            .as_mut()
            .filter(|active| active.id == self.id)
        {
            active.admitting = false;
        }
    }

    /// Reserve a counter that is free across all coordinator sessions on this NCP.
    #[must_use]
    pub fn reserve(
        &self,
        counter: u8,
        generation: u64,
        acknowledged: bool,
    ) -> Option<ApsReservation> {
        let mut state = self.sessions.lock();
        if !state.admits(self.id) || state.slots.contains_key(&counter) {
            return None;
        }
        state.slots.insert(
            counter,
            Slot {
                owner: self.id,
                generation,
                acknowledged,
                phase: Phase::Queued,
            },
        );
        drop(state);
        Some(ApsReservation {
            admission: None,
            session: self.clone(),
            counter,
            generation,
        })
    }

    /// Consume confirmation for its reserved counter. Return a generation only for this session.
    #[must_use]
    pub fn confirm(&self, counter: u8) -> Option<u64> {
        let mut state = self.sessions.lock();
        if state
            .active
            .as_ref()
            .is_none_or(|active| active.id != self.id)
        {
            return None;
        }
        let slot = state
            .slots
            .get_mut(&counter)
            .filter(|slot| slot.acknowledged)?;
        let generation = (slot.owner == self.id).then_some(slot.generation);
        match &mut slot.phase {
            Phase::Queued | Phase::Submitting { confirmed: true } => return None,
            Phase::Submitting { confirmed } => *confirmed = true,
            Phase::AwaitingConfirmation => {
                state.slots.remove(&counter);
            }
        }
        generation
    }
}

impl ApsReservation {
    /// Require a live eligibility check immediately before calling the driver.
    #[must_use]
    pub fn with_admission(mut self, admission: Arc<dyn ApsAdmission>) -> Self {
        self.admission = Some(admission);
        self
    }

    #[cfg(feature = "driver")]
    pub(crate) const fn counter(&self) -> u8 {
        self.counter
    }

    #[cfg(feature = "driver")]
    pub(crate) fn admit(&self, scope: Option<&ZdpOperationScope>) -> Result<(), Error> {
        // Run application code outside the session lock. A panicking policy denies this frame.
        if let Some(admission) = &self.admission
            && !catch_unwind(AssertUnwindSafe(|| admission.permits_transmission())).unwrap_or(false)
        {
            return Err(Error::ApsAdmissionDenied);
        }
        let mut state = self.session.sessions.lock();
        if scope.is_some_and(ZdpOperationScope::is_revoked) {
            return Err(Error::ZdpOperationCancelled);
        }
        if !state.admits(self.session.id) {
            return Err(Error::ActorUnavailable);
        }
        self.slot(&mut state)
            .expect("queued reservation exists")
            .phase = Phase::Submitting { confirmed: false };
        drop(state);
        Ok(())
    }

    #[cfg(feature = "driver")]
    pub(crate) fn finish(&self, accepted: bool) {
        let mut state = self.session.sessions.lock();
        let slot = self.slot(&mut state).expect("admitted reservation exists");
        if accepted
            && slot.acknowledged
            && matches!(slot.phase, Phase::Submitting { confirmed: false })
        {
            slot.phase = Phase::AwaitingConfirmation;
        } else {
            state.slots.remove(&self.counter);
        }
    }

    fn slot<'a>(&self, state: &'a mut State) -> Option<&'a mut Slot> {
        state
            .slots
            .get_mut(&self.counter)
            .filter(|slot| slot.owner == self.session.id && slot.generation == self.generation)
    }
}

impl Drop for ApsReservation {
    fn drop(&mut self) {
        let mut state = self.session.sessions.lock();
        if self
            .slot(&mut state)
            .is_some_and(|slot| matches!(slot.phase, Phase::Queued))
        {
            state.slots.remove(&self.counter);
        }
    }
}

#[cfg(all(test, feature = "driver"))]
mod tests {
    use super::{ApsSessions, Error};

    const COUNTER: u8 = u8::MAX;
    const GENERATION: u64 = 0;

    #[test]
    fn a_late_confirmation_releases_only_the_retired_sessions_counter() {
        let sessions = ApsSessions::default();
        let owner = sessions.claim().unwrap();
        let session = owner.session();
        let pending = session.reserve(COUNTER, GENERATION, true).unwrap();
        pending.admit(None).unwrap();
        drop(owner);

        let next = sessions.claim().unwrap();
        let next = next.session();
        assert!(next.reserve(COUNTER, GENERATION, true).is_none());
        assert_eq!(next.confirm(COUNTER), None);
        assert!(next.reserve(COUNTER, GENERATION, true).is_none());
        pending.finish(true);
        assert!(next.reserve(COUNTER, GENERATION, true).is_some());
    }

    #[test]
    fn stopping_revokes_admission_and_releases_cancelled_queued_counters() {
        let sessions = ApsSessions::default();
        let owner = sessions.claim().unwrap();
        let session = owner.session();
        let queued = session.reserve(COUNTER, GENERATION, true).unwrap();
        session.revoke();
        assert!(matches!(queued.admit(None), Err(Error::ActorUnavailable)));
        assert!(matches!(sessions.claim(), Err(Error::ApsSessionInUse)));
        drop(queued);
        drop(owner);
        assert!(
            sessions
                .claim()
                .unwrap()
                .session()
                .reserve(COUNTER, GENERATION, true)
                .is_some()
        );
    }
}
