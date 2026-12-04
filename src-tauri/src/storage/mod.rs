//! Local persistence in one SQLite file in the app data directory.
//!
//! Owns: agents and their versions, runs and their events, schedule triggers,
//! and small app settings. API keys are NOT stored here (see `credentials`).
//!
//! Schema (see `migrations.rs`):
//! - `agents(id, name, kind, description, flow_yaml, status, current_version, created_at, updated_at)`
//! - `agent_versions(agent_id, version, flow_yaml, change_summary, created_at)`
//! - `runs(id, agent_id, agent_version, trigger, status, started_at, finished_at,
//!    outputs_json, error_message, pause_reasons_json, snapshot_json)`
//! - `run_events(run_id, seq, event_json, created_at)`
//! - `run_inputs(run_id, inputs_json)`: the inputs each run started with
//! - `triggers(id, agent_id, cron_expression, timezone, enabled, missed_run_policy,
//!    inputs_json, last_fired_at, next_fire_at, created_at)`
//! - `settings(key, value)`
//! - `chains(...)`, `chain_steps(...)`: chains of agents (see `chains.rs`)
//! - `agent_settings(agent_id, key, value_json, updated_at)`: per-agent JSON settings
//! - `builder_messages(id, agent_id, role, text, explanation, status, version_before,
//!    version_after, changed_step_ids, created_at)`: the builder chat (see `builder_messages.rs`)
//! - `node_layouts(agent_id, version, node_id, x, y, width, height, collapsed)` and
//!   `canvas_viewports(agent_id, x, y, zoom, updated_at)`: the Nodes view layout (see `node_layouts.rs`)
//! - `canvas_notes(agent_id, version, note_id, x, y, w, h, text, color)`: sticky notes on the
//!   Nodes canvas, per version and copied forward (see `canvas_notes.rs`)
//!
//! `Database` is cheap to share (`Arc<Database>`); every method takes `&self`
//! and locks the single connection for the duration of the call.

pub mod agent_settings;
pub mod agents;
pub mod builder_messages;
pub mod canvas_notes;
pub mod chains;
pub mod chatbot_setups;
mod codec;
pub mod deployments;
mod maintenance;
mod migrations;
pub mod models;
pub mod node_layouts;
#[cfg(feature = "phone-access")]
pub mod phone_runs;
pub mod quality;
pub mod run_inputs;
pub mod runs;
pub mod settings;
#[cfg(test)]
pub(crate) mod test_support;
pub mod triggers;
pub mod trusted_hosts;

use std::path::Path;
use std::sync::{Mutex, MutexGuard};
use std::time::Duration;

use rusqlite::Connection;

use crate::error::{AppError, AppResult};

/// How long a statement waits for another connection's lock before failing.
const BUSY_TIMEOUT: Duration = Duration::from_secs(5);

/// How long `open_exclusive` waits between two attempts while the file is locked.
const OPEN_RETRY_PAUSE: Duration = Duration::from_secs(2);

/// Whether SQLite refused because another connection or process holds a lock.
fn is_locked(error: &rusqlite::Error) -> bool {
    matches!(error.sqlite_error_code(), Some(rusqlite::ErrorCode::DatabaseBusy | rusqlite::ErrorCode::DatabaseLocked))
}

#[derive(Debug)]
pub struct Database {
    connection: Mutex<Connection>,
}

impl Database {
    /// Opens (creating if needed) the database file and applies pending migrations.
    ///
    /// The file uses write-ahead logging with `synchronous = NORMAL`: a write is one
    /// append to the `-wal` file instead of a rewrite of the journal plus two syncs,
    /// which makes the run-event inserts of a running agent much cheaper. A commit
    /// survives an app crash; only a power loss can drop the last commits, never
    /// corrupt the file.
    pub fn open(path: &Path) -> AppResult<Self> {
        let connection = Connection::open(path)?;
        let journal_mode: String = connection.pragma_update_and_check(None, "journal_mode", "WAL", |row| row.get(0))?;
        if !journal_mode.eq_ignore_ascii_case("wal") {
            log::warn!("the database stays in {journal_mode} journal mode (write-ahead logging is not available)");
        }
        connection.pragma_update(None, "synchronous", "NORMAL")?;
        Self::from_connection(connection)
    }

    /// Opens the database for a host that is the only process using the file and keeps
    /// it on a network file system (Graphrt Studio's team volume, Amazon EFS over NFS).
    ///
    /// Write-ahead logging normally shares its index through a memory-mapped `-shm` file
    /// and `fcntl` locks, which network file systems do not keep coherent: writes then
    /// fail with "database is locked" although nobody else holds the file. With
    /// `locking_mode = EXCLUSIVE` set before the first access, the log keeps its index in
    /// the process's own memory and takes the file lock once, for good. That is only safe
    /// when no other process opens the file, which the host guarantees (Studio holds a
    /// lock on its data folder first).
    ///
    /// A task that was stopped hard can leave its file lock on the volume until the
    /// server drops it, so opening retries for up to `wait` before it gives up.
    ///
    /// @throws AppError::Database - when the file cannot be opened, or stayed locked for `wait`
    pub fn open_exclusive(path: &Path, wait: Duration) -> AppResult<Self> {
        let started = std::time::Instant::now();
        loop {
            match Self::try_open_exclusive(path) {
                Err(AppError::Database(error)) if is_locked(&error) && started.elapsed() < wait => {
                    log::warn!("the database is still locked by an earlier process, trying again: {error}");
                    std::thread::sleep(OPEN_RETRY_PAUSE);
                }
                other => return other,
            }
        }
    }

    fn try_open_exclusive(path: &Path) -> AppResult<Self> {
        let connection = Connection::open(path)?;
        // Before the first read of the file: afterwards the mode does not take hold.
        connection.pragma_update(None, "locking_mode", "EXCLUSIVE")?;
        let journal_mode: String = connection.pragma_update_and_check(None, "journal_mode", "WAL", |row| row.get(0))?;
        if !journal_mode.eq_ignore_ascii_case("wal") {
            log::warn!("the database stays in {journal_mode} journal mode (write-ahead logging is not available)");
        }
        connection.pragma_update(None, "synchronous", "NORMAL")?;
        Self::from_connection(connection)
    }

    /// In-memory database for tests.
    pub fn open_in_memory() -> AppResult<Self> {
        Self::from_connection(Connection::open_in_memory()?)
    }

    fn from_connection(connection: Connection) -> AppResult<Self> {
        connection.pragma_update(None, "foreign_keys", "ON")?;
        // Another connection to the file (e.g. a second app instance starting up)
        // waits for a lock instead of failing at once with SQLITE_BUSY.
        connection.busy_timeout(BUSY_TIMEOUT)?;
        migrations::apply(&connection)?;
        agents::upgrade_stored_flows(&connection)?;
        Ok(Self { connection: Mutex::new(connection) })
    }

    /// Locks the connection. A poisoned lock means a previous call panicked mid-write.
    pub(crate) fn lock(&self) -> AppResult<MutexGuard<'_, Connection>> {
        self.connection.lock().map_err(|_| AppError::Internal("database lock poisoned".into()))
    }
}

/// Current time as an RFC 3339 string (UTC), the format of every timestamp column.
pub fn now_rfc3339() -> String {
    chrono::Utc::now().to_rfc3339()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn pragma_text(database: &Database, pragma: &str) -> String {
        let connection = database.lock().unwrap();
        let value: rusqlite::types::Value =
            connection.query_row(&format!("PRAGMA {pragma}"), [], |row| row.get(0)).unwrap();
        match value {
            rusqlite::types::Value::Integer(number) => number.to_string(),
            rusqlite::types::Value::Text(text) => text,
            other => format!("{other:?}"),
        }
    }

    #[test]
    fn a_file_database_uses_write_ahead_logging() {
        let directory = tempfile::tempdir().unwrap();
        let database = Database::open(&directory.path().join("graphrt.db")).unwrap();
        assert_eq!(pragma_text(&database, "journal_mode"), "wal");
        // 1 = NORMAL
        assert_eq!(pragma_text(&database, "synchronous"), "1");
        assert_eq!(pragma_text(&database, "foreign_keys"), "1");
        assert_eq!(pragma_text(&database, "busy_timeout"), "5000");
    }

    #[test]
    fn write_ahead_logging_survives_a_reopen() {
        let directory = tempfile::tempdir().unwrap();
        let path = directory.path().join("graphrt.db");
        drop(Database::open(&path).unwrap());
        let reopened = Database::open(&path).unwrap();
        assert_eq!(pragma_text(&reopened, "journal_mode"), "wal");
    }

    #[test]
    fn an_in_memory_database_enforces_foreign_keys_and_waits_for_locks() {
        let database = Database::open_in_memory().unwrap();
        assert_eq!(pragma_text(&database, "foreign_keys"), "1");
        assert_eq!(pragma_text(&database, "busy_timeout"), "5000");
    }

    #[test]
    fn an_exclusive_database_keeps_its_log_in_memory_and_survives_a_reopen() {
        let directory = tempfile::tempdir().unwrap();
        let path = directory.path().join("graphrt.db");
        let database = Database::open_exclusive(&path, Duration::ZERO).unwrap();
        assert_eq!(pragma_text(&database, "journal_mode"), "wal");
        assert_eq!(pragma_text(&database, "locking_mode"), "exclusive");
        let agent = database
            .create_agent(models::NewAgent {
                name: "Kept".into(),
                kind: models::AgentKind::Task,
                description: String::new(),
                flow_yaml: "nodes: []".into(),
            })
            .unwrap();
        // No shared-memory index file: the whole point on a network volume.
        assert!(!directory.path().join("graphrt.db-shm").exists());
        drop(database);
        let reopened = Database::open_exclusive(&path, Duration::ZERO).unwrap();
        assert_eq!(reopened.get_agent(&agent.id).unwrap().name, "Kept");
        reopened.delete_agent(&agent.id).unwrap();
    }

    #[test]
    fn an_exclusive_open_waits_for_a_lock_to_go_and_then_gives_up() {
        let directory = tempfile::tempdir().unwrap();
        let path = directory.path().join("graphrt.db");
        let first = Database::open_exclusive(&path, Duration::ZERO).unwrap();
        let started = std::time::Instant::now();
        let refused = Database::open_exclusive(&path, Duration::from_millis(100));
        assert!(matches!(refused, Err(AppError::Database(ref error)) if is_locked(error)), "{refused:?}");
        assert!(started.elapsed() >= Duration::from_millis(100));
        let releaser = std::thread::spawn(move || {
            std::thread::sleep(Duration::from_millis(500));
            drop(first);
        });
        Database::open_exclusive(&path, Duration::from_secs(30)).unwrap();
        releaser.join().unwrap();
    }
}
