//! What the app keeps about an imported project, in the agent's settings (removed with the
//! agent): the folder, the main workflow, the fingerprint of the files last read, and per agent
//! version the copy of the workflows the main workflow runs.
//!
//! The main workflow itself is the agent's flow (`agents.flow_yaml` and `agent_versions`), so
//! the Steps view, version history and restore work as for any agent. The workflows it runs are
//! kept next to it here, one copy per set of files (keyed by fingerprint), and each agent version
//! points at the copy it was made from. A run always runs saved copies: a paused run resumes on
//! exactly what it started with.

use std::collections::BTreeMap;
use std::path::PathBuf;

use serde::{Deserialize, Serialize};

use crate::error::AppResult;
use crate::storage::Database;

/// Agent setting key of the project record.
pub const RECORD_KEY: &str = "project";
/// Prefix of the agent setting keys holding a copy of the linked workflows.
const COPY_KEY_PREFIX: &str = "project_copy:";

/// Budgets of `graphrt.yaml`'s `run` block the app applies.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Budgets {
    pub timeout_ms: Option<u64>,
    pub max_steps: Option<u64>,
    pub max_tokens_per_run: Option<u64>,
}

/// An imported agent's project.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ProjectRecord {
    /// The project folder (absolute).
    pub folder: PathBuf,
    /// The main workflow, relative to `folder`.
    pub main: String,
    /// Fingerprint of the files read last.
    pub fingerprint: String,
    /// When the folder was read last (RFC 3339).
    pub read_at: String,
    #[serde(default)]
    pub budgets: Budgets,
    /// Agent version -> fingerprint of the copy it runs.
    #[serde(default)]
    pub copies: BTreeMap<i64, String>,
    /// Made by the builder (see [`super::built`]), not imported: the folder mirrors the agent
    /// and runs keep the agent's own workspace, as for any agent made in the app.
    #[serde(default)]
    pub built: bool,
}

impl ProjectRecord {
    /// The fingerprint of the copy `version` runs: its own, else the newest one before it (a
    /// version edited in the app keeps the workflows it was edited from).
    pub fn copy_for(&self, version: i64) -> Option<&str> {
        self.copies.range(..=version).next_back().map(|(_, fingerprint)| fingerprint.as_str())
    }
}

/// The linked workflows of one copy, by name.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct LinkedCopy {
    pub linked: Vec<(String, String)>,
}

/// The project of `agent_id`, `None` for an agent that was not imported.
///
/// # Errors
/// Storage errors, a damaged record.
pub fn load(db: &Database, agent_id: &str) -> AppResult<Option<ProjectRecord>> {
    db.get_agent_setting(agent_id, RECORD_KEY)?
        .map(|value| serde_json::from_value(value).map_err(Into::into))
        .transpose()
}

/// Saves the project record of `agent_id`.
///
/// # Errors
/// Storage errors.
pub fn save(db: &Database, agent_id: &str, record: &ProjectRecord) -> AppResult<()> {
    db.set_agent_setting(agent_id, RECORD_KEY, &serde_json::to_value(record)?)
}

/// Saves the copy `fingerprint` of the linked workflows (once).
///
/// # Errors
/// Storage errors.
pub fn save_copy(db: &Database, agent_id: &str, fingerprint: &str, copy: &LinkedCopy) -> AppResult<()> {
    let key = copy_key(fingerprint);
    if db.get_agent_setting(agent_id, &key)?.is_some() {
        return Ok(());
    }
    db.set_agent_setting(agent_id, &key, &serde_json::to_value(copy)?)
}

/// The copy `fingerprint`, empty when it was never saved.
///
/// # Errors
/// Storage errors, a damaged copy.
pub fn load_copy(db: &Database, agent_id: &str, fingerprint: &str) -> AppResult<LinkedCopy> {
    match db.get_agent_setting(agent_id, &copy_key(fingerprint))? {
        Some(value) => Ok(serde_json::from_value(value)?),
        None => Ok(LinkedCopy::default()),
    }
}

fn copy_key(fingerprint: &str) -> String {
    format!("{COPY_KEY_PREFIX}{fingerprint}")
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;

    #[test]
    fn a_version_runs_its_own_copy_or_the_one_it_was_edited_from() {
        let record = ProjectRecord {
            folder: PathBuf::from("/work/shop"),
            main: "workflows/report.yaml".into(),
            fingerprint: "b".into(),
            read_at: "t".into(),
            budgets: Budgets::default(),
            copies: BTreeMap::from([(1, "a".to_owned()), (3, "b".to_owned())]),
            built: false,
        };
        assert_eq!(record.copy_for(1), Some("a"));
        assert_eq!(record.copy_for(2), Some("a"));
        assert_eq!(record.copy_for(4), Some("b"));
        assert_eq!(record.copy_for(0), None);
        let round_trip: ProjectRecord = serde_json::from_value(serde_json::to_value(&record).unwrap()).unwrap();
        assert_eq!(round_trip, record);
    }
}
