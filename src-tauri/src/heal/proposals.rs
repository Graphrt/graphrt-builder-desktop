//! Proposals waiting for a person. They are kept here, not on the screen, so that what is saved
//! on "Apply" is exactly what graphrt-heal proved and its guard checked, never text the screen
//! sends back.

use std::collections::VecDeque;
use std::sync::Mutex;

use crate::error::{AppError, AppResult};
use crate::storage::models::Agent;
use crate::storage::Database;

/// Proposals kept at most; the oldest is dropped first.
const MAX_WAITING: usize = 20;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Waiting {
    pub id: String,
    pub agent_id: String,
    /// The version of the agent the proposal was made for.
    pub base_version: i64,
    pub flow_yaml: String,
    pub summary: String,
}

/// The proposals that nobody has approved or refused yet.
#[derive(Debug, Default)]
pub struct HealProposals {
    waiting: Mutex<VecDeque<Waiting>>,
}

impl HealProposals {
    fn lock(&self) -> std::sync::MutexGuard<'_, VecDeque<Waiting>> {
        self.waiting.lock().unwrap_or_else(std::sync::PoisonError::into_inner)
    }

    /// Keeps a proposal and returns its id.
    pub fn keep(&self, agent_id: &str, base_version: i64, flow_yaml: String, summary: String) -> String {
        let id = uuid::Uuid::new_v4().to_string();
        let mut waiting = self.lock();
        // One proposal per agent: a newer one replaces the older.
        waiting.retain(|item| item.agent_id != agent_id);
        waiting.push_back(Waiting { id: id.clone(), agent_id: agent_id.to_owned(), base_version, flow_yaml, summary });
        while waiting.len() > MAX_WAITING {
            waiting.pop_front();
        }
        id
    }

    fn take(&self, id: &str) -> AppResult<Waiting> {
        let mut waiting = self.lock();
        let position = waiting.iter().position(|item| item.id == id);
        position.and_then(|position| waiting.remove(position)).ok_or_else(|| {
            AppError::NotFound("this proposed fix (it may have been approved, refused or replaced)".into())
        })
    }

    /// Refuses a proposal: it is forgotten and nothing changes.
    ///
    /// # Errors
    /// `NotFound` for an id that is not waiting.
    pub fn refuse(&self, id: &str) -> AppResult<()> {
        self.take(id).map(|_| ())
    }

    /// Approves a proposal: the agent gets the edited document as its next version.
    ///
    /// # Errors
    /// `NotFound` for an id that is not waiting; `VersionConflict` when the agent changed since
    /// the proposal was made (the proposal is then forgotten: it was proved for another version).
    pub fn approve(&self, db: &Database, id: &str) -> AppResult<Agent> {
        let item = self.take(id)?;
        db.update_agent_flow_from_version(&item.agent_id, item.base_version, &item.flow_yaml, &item.summary)
    }
}
