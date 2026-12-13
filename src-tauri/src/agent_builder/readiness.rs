//! Whether a build is ready to run.
//!
//! Item 378's rerun 8 saved agents whose check against the request ended "0 of 13 items met" because the agent did not
//! run (a plugin refused a step, a file was missing), and said so in the chat only: the agent looked finished. After the
//! repair rounds of the check, a build whose agent still does not run because of a run error (not because an item of the
//! request is not met) is marked not ready. The mark is kept with the agent for the version that was checked; the
//! Problems list and the Home "Needs you" list show it (`problems`), with the step and what it said, and it ends with the
//! next change of the agent or the next check that runs the agent to the end.

use serde::{Deserialize, Serialize};

use crate::error::AppResult;
use crate::storage::Database;

/// The key of the mark in the agent's settings.
const KEY: &str = "build_not_ready";

/// What the check found when the agent did not run.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct NotReady {
    /// The version of the agent that was checked.
    pub version: i64,
    /// What the run ended with, masked and short: the step and its error.
    pub reason: String,
}

/// Marks `agent_id` not ready for `version`.
///
/// # Errors
/// Storage errors.
pub(crate) fn mark(db: &Database, agent_id: &str, version: i64, reason: &str) -> AppResult<()> {
    let value = serde_json::to_value(NotReady { version, reason: reason.to_owned() })?;
    db.set_agent_setting(agent_id, KEY, &value)
}

/// Takes the mark off `agent_id`.
///
/// # Errors
/// Storage errors.
pub(crate) fn clear(db: &Database, agent_id: &str) -> AppResult<()> {
    db.delete_agent_setting(agent_id, KEY)
}

/// The mark of `agent_id` when it holds for the agent as it is now: a change after the check ends it.
pub fn current(db: &Database, agent_id: &str) -> Option<NotReady> {
    let mark = db
        .get_agent_setting(agent_id, KEY)
        .ok()
        .flatten()
        .and_then(|value| serde_json::from_value::<NotReady>(value).ok())?;
    let agent = db.get_agent(agent_id).ok()?;
    (mark.version == agent.current_version).then_some(mark)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::storage::models::{AgentKind, NewAgent};

    fn agent(db: &Database) -> crate::storage::models::Agent {
        db.create_agent(NewAgent {
            name: "A".into(),
            kind: AgentKind::Task,
            description: "d".into(),
            flow_yaml: "version: \"1\"\nname: a\ngraph:\n  nodes: []\n  edges: []\n".into(),
        })
        .unwrap()
    }

    #[test]
    fn the_mark_holds_for_the_checked_version_and_ends_with_a_change() {
        let db = Database::open_in_memory().unwrap();
        let agent = agent(&db);
        assert_eq!(current(&db, &agent.id), None);
        mark(&db, &agent.id, agent.current_version, "step `a` failed: boom").unwrap();
        let found = current(&db, &agent.id).unwrap();
        assert_eq!(found.reason, "step `a` failed: boom");
        // A new version: the mark is about the old one.
        db.update_agent_flow(&agent.id, "version: \"1\"\nname: b\ngraph:\n  nodes: []\n  edges: []\n", "changed")
            .unwrap();
        assert_eq!(current(&db, &agent.id), None);
    }

    #[test]
    fn a_check_that_runs_the_agent_to_the_end_takes_the_mark_off() {
        let db = Database::open_in_memory().unwrap();
        let agent = agent(&db);
        mark(&db, &agent.id, agent.current_version, "x").unwrap();
        clear(&db, &agent.id).unwrap();
        assert_eq!(current(&db, &agent.id), None);
        clear(&db, &agent.id).unwrap();
    }
}
