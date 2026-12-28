//! The parts of a vault transition that other domains supply.
//!
//! Composition registers one participant per [`TransitionOwner`]. The transition decides when each
//! one runs; a participant only knows how to pause and resume its own work.

use super::transition_order::{RESUME_ORDER, TransitionOwner, resume_in_order};
use std::pin::Pin;
use std::sync::Arc;

type BoxFuture<T> = Pin<Box<dyn Future<Output = T> + Send>>;
type Pause = Box<dyn Fn() -> BoxFuture<Result<(), String>> + Send + Sync>;
type Check = Box<dyn Fn() -> Result<(), String> + Send + Sync>;
type PlanClosedWork = Box<dyn Fn() -> ClosedWork + Send + Sync>;

/// Work that runs while the vault is paused and its pools are closed. It cannot fail the
/// transition.
pub(crate) type ClosedWork = Box<dyn FnOnce() -> BoxFuture<()> + Send>;

/// How one owner takes part in a vault transition. A step that is not set does nothing.
#[derive(Default)]
pub(crate) struct TransitionParticipant {
    pause: Option<Pause>,
    resume: Option<Check>,
    allow_replacement: Option<Check>,
    plan_closed_work: Option<PlanClosedWork>,
}

impl TransitionParticipant {
    /// Stops the owner's work and waits until it has drained.
    pub(crate) fn on_pause<P>(mut self, pause: impl Fn() -> P + Send + Sync + 'static) -> Self
    where
        P: Future<Output = Result<(), String>> + Send + 'static,
    {
        self.pause = Some(Box::new(move || Box::pin(pause())));
        self
    }

    /// Starts the owner's work again for the vault that is active now. It also runs after a pause
    /// that failed or never happened.
    pub(crate) fn on_resume(
        mut self,
        resume: impl Fn() -> Result<(), String> + Send + Sync + 'static,
    ) -> Self {
        self.resume = Some(Box::new(resume));
        self
    }

    /// Refuses a transition that moves or replaces the vault while the owner holds work that
    /// cannot survive it. Asked before the first pause and again after the last one.
    #[cfg_attr(mobile, allow(dead_code))]
    pub(crate) fn allow_replacement(
        mut self,
        check: impl Fn() -> Result<(), String> + Send + Sync + 'static,
    ) -> Self {
        self.allow_replacement = Some(Box::new(check));
        self
    }

    /// Plans, before the first pause, the work the owner does once the pools are closed.
    pub(crate) fn plan_closed_work(
        mut self,
        plan: impl Fn() -> ClosedWork + Send + Sync + 'static,
    ) -> Self {
        self.plan_closed_work = Some(Box::new(plan));
        self
    }
}

/// Every owner's participant, shared by the running transition and its cleanup.
#[derive(Clone)]
pub(crate) struct TransitionParticipants {
    entries: Arc<[(TransitionOwner, TransitionParticipant)]>,
}

impl TransitionParticipants {
    /// Asks `participant` for each owner, so composition matches every owner and forgets none.
    pub(crate) fn new(participant: impl Fn(TransitionOwner) -> TransitionParticipant) -> Self {
        Self {
            entries: RESUME_ORDER
                .iter()
                .map(|owner| (*owner, participant(*owner)))
                .collect(),
        }
    }

    fn participants(&self) -> impl Iterator<Item = &TransitionParticipant> {
        self.entries.iter().map(|(_, participant)| participant)
    }

    fn of(&self, owner: TransitionOwner) -> Option<&TransitionParticipant> {
        self.entries
            .iter()
            .find_map(|(entry, participant)| (*entry == owner).then_some(participant))
    }

    pub(super) async fn pause(&self, owner: TransitionOwner) -> Result<(), String> {
        match self.of(owner).and_then(|entry| entry.pause.as_ref()) {
            Some(pause) => pause().await,
            None => Ok(()),
        }
    }

    /// Resumes every owner in the recorded order and returns the first error.
    pub(super) fn resume_all(&self) -> Result<(), String> {
        resume_in_order(
            |owner| match self.of(owner).and_then(|entry| entry.resume.as_ref()) {
                Some(resume) => resume(),
                None => Ok(()),
            },
        )
    }

    /// The first reason an owner has against moving or replacing the vault.
    pub(super) fn check_replacement(&self) -> Result<(), String> {
        self.participants()
            .filter_map(|entry| entry.allow_replacement.as_ref())
            .try_for_each(|check| check())
    }

    pub(super) fn plan_closed_work(&self) -> Vec<ClosedWork> {
        self.participants()
            .filter_map(|entry| entry.plan_closed_work.as_ref())
            .map(|plan| plan())
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::super::transition_order::{PAUSE_ORDER, pause_in_order};
    use super::*;
    use std::sync::Mutex;

    type Log = Arc<Mutex<Vec<String>>>;

    fn record(log: &Log, step: &str, owner: TransitionOwner) {
        log.lock().unwrap().push(format!("{step} {owner:?}"));
    }

    /// Participants that record each step, where sync refuses replacement and plans closed work.
    fn recorded(log: &Log) -> TransitionParticipants {
        TransitionParticipants::new(|owner| {
            let (pause, resume, plan) = (log.clone(), log.clone(), log.clone());
            let entry = TransitionParticipant::default()
                .on_pause(move || {
                    record(&pause, "pause", owner);
                    std::future::ready(Ok(()))
                })
                .on_resume(move || {
                    record(&resume, "resume", owner);
                    Ok(())
                });
            if owner != TransitionOwner::Sync {
                return entry;
            }
            entry
                .allow_replacement(|| Err("sync holds the vault".to_string()))
                .plan_closed_work(move || {
                    record(&plan, "plan", owner);
                    let seal = plan.clone();
                    Box::new(move || Box::pin(async move { record(&seal, "seal", owner) }))
                })
        })
    }

    #[tokio::test]
    async fn each_step_reaches_the_participant_of_its_owner() {
        let log = Log::default();
        let participants = recorded(&log);
        assert_eq!(
            participants.check_replacement().unwrap_err(),
            "sync holds the vault"
        );
        let work = participants.plan_closed_work();
        pause_in_order(|owner| participants.pause(owner))
            .await
            .unwrap();
        for work in work {
            work().await;
        }
        participants.resume_all().unwrap();

        let mut expected = vec!["plan Sync".to_string()];
        expected.extend(PAUSE_ORDER.iter().map(|owner| format!("pause {owner:?}")));
        expected.push("seal Sync".to_string());
        expected.extend(RESUME_ORDER.iter().map(|owner| format!("resume {owner:?}")));
        assert_eq!(*log.lock().unwrap(), expected);
    }

    #[tokio::test]
    async fn an_owner_without_steps_never_holds_a_transition() {
        let participants = TransitionParticipants::new(|_| TransitionParticipant::default());
        participants.check_replacement().unwrap();
        assert!(participants.plan_closed_work().is_empty());
        for owner in PAUSE_ORDER {
            participants.pause(*owner).await.unwrap();
        }
        participants.resume_all().unwrap();
    }
}
