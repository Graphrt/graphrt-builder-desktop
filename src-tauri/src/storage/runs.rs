//! Runs, their ordered event log and paused-run snapshots.
//!
//! Status transitions enforced here:
//! `Running → Paused → Running → …` and `Running | Paused → Succeeded | Failed | Aborted`.
//! A terminal run is never changed again, so a late `finish_run` from a racing
//! task cannot overwrite e.g. an `Aborted` run with `Succeeded`.

use rusqlite::{params, Connection, OptionalExtension, Row};

use super::agents::ensure_agent_exists;
use super::codec::{json_column, json_to_text, optional_json_column};
use super::models::{Run, RunEventRecord, RunFilter, RunStatus, RunTrigger};
use super::{now_rfc3339, Database};
use crate::error::{AppError, AppResult};

/// `error_type` is not stored: it is read from the failed run's own `run_failed` event (the
/// failing step's error kind, e.g. `setup_required`), newest first, so it costs one index
/// lookup per failed run and nothing for the others.
pub(super) const RUN_COLUMNS: &str = "id, agent_id, agent_version, \"trigger\", status, started_at, finished_at, \
     outputs_json, error_message, pause_reasons_json, \
     CASE WHEN status = 'failed' THEN (SELECT json_extract(failure.event_json, '$.error_type') \
         FROM run_events AS failure \
         WHERE failure.run_id = runs.id AND json_extract(failure.event_json, '$.type') = 'run_failed' \
         ORDER BY failure.seq DESC LIMIT 1) END AS error_type";

const DEFAULT_RUN_LIST_LIMIT: i64 = 100;
const MAX_RUN_LIST_LIMIT: i64 = 1000;
const INTERRUPTED_RUN_MESSAGE: &str = "The app closed while this run was in progress";
const MEMORY_STOP_PREFIX: &str = "The team's memory was full (limit ";
const MEMORY_STOP_SUFFIX: &str = " MB) and the app was stopped while this run was in progress";

/// The error of a run that a Studio host cut off because the team used more memory than its limit
/// (`limit_mb`), told to the new process by the host that stopped the old one.
pub fn memory_stop_message(limit_mb: u64) -> String {
    format!("{MEMORY_STOP_PREFIX}{limit_mb}{MEMORY_STOP_SUFFIX}")
}

/// The limit (MB) in an error made by [`memory_stop_message`]; none for any other error.
pub fn memory_stop_limit(message: &str) -> Option<u64> {
    message.strip_prefix(MEMORY_STOP_PREFIX)?.strip_suffix(MEMORY_STOP_SUFFIX)?.parse().ok()
}

impl Database {
    /// Inserts a run in status `Running` with a new id, `started_at = now`.
    pub fn insert_run(&self, agent_id: &str, agent_version: i64, trigger: RunTrigger) -> AppResult<Run> {
        if agent_version < 1 {
            return Err(AppError::InvalidInput(format!("agent version must be at least 1, got {agent_version}")));
        }
        let run = Run {
            id: uuid::Uuid::new_v4().to_string(),
            agent_id: agent_id.to_string(),
            agent_version,
            trigger,
            status: RunStatus::Running,
            started_at: now_rfc3339(),
            finished_at: None,
            outputs: None,
            error_message: None,
            error_type: None,
            pause_reasons: None,
        };
        let connection = self.lock()?;
        // Checked up front so callers get NotFound instead of a raw foreign-key error.
        ensure_agent_exists(&connection, agent_id)?;
        connection.execute(
            "INSERT INTO runs (id, agent_id, agent_version, \"trigger\", status, started_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
            params![run.id, run.agent_id, run.agent_version, run.trigger, run.status, run.started_at],
        )?;
        Ok(run)
    }

    /// Appends one event (graphrt `Event` as JSON) with the next `seq` for this run.
    ///
    /// # Errors
    /// `NotFound` when the run does not exist.
    pub fn append_run_event(&self, run_id: &str, event: &serde_json::Value) -> AppResult<i64> {
        let connection = self.lock()?;
        insert_run_event(&connection, run_id, event, &now_rfc3339())
    }

    /// Appends `events` in order in one transaction (one disk sync instead of one per
    /// event); returns each one's `seq`. Either every event is stored or none is.
    ///
    /// # Errors
    /// `NotFound` when the run does not exist.
    pub fn append_run_events(&self, run_id: &str, events: &[serde_json::Value]) -> AppResult<Vec<i64>> {
        if events.is_empty() {
            return Ok(Vec::new());
        }
        let connection = self.lock()?;
        let transaction = connection.unchecked_transaction()?;
        let created_at = now_rfc3339();
        let seqs = events
            .iter()
            .map(|event| insert_run_event(&transaction, run_id, event, &created_at))
            .collect::<AppResult<Vec<i64>>>()?;
        transaction.commit()?;
        Ok(seqs)
    }

    /// Every paused run (oldest first) with its pause reasons, for approval expiry.
    /// Reads through the `runs_by_status` index instead of scanning every run.
    pub fn list_paused_runs(&self) -> AppResult<Vec<Run>> {
        let connection = self.lock()?;
        let mut statement = connection.prepare_cached(&format!(
            "SELECT {RUN_COLUMNS} FROM runs WHERE status = ?1 ORDER BY started_at ASC, rowid ASC"
        ))?;
        let runs = statement.query_map([RunStatus::Paused], map_run_row)?.collect::<Result<Vec<_>, _>>()?;
        Ok(runs)
    }

    /// Marks the run paused, storing the graphrt snapshot JSON and the pause reasons.
    pub fn mark_run_paused(
        &self,
        run_id: &str,
        snapshot_json: &str,
        pause_reasons: &serde_json::Value,
    ) -> AppResult<()> {
        // A snapshot that does not parse could never be resumed; reject it now.
        serde_json::from_str::<serde_json::Value>(snapshot_json)
            .map_err(|parse_error| AppError::InvalidInput(format!("run snapshot is not valid JSON: {parse_error}")))?;
        let connection = self.lock()?;
        require_status(&connection, run_id, &[RunStatus::Running], "pause")?;
        connection.execute(
            "UPDATE runs SET status = ?1, snapshot_json = ?2, pause_reasons_json = ?3 WHERE id = ?4",
            params![RunStatus::Paused, snapshot_json, json_to_text(pause_reasons), run_id],
        )?;
        Ok(())
    }

    /// Back to `Running` after a resume; clears the snapshot and pause reasons.
    pub fn mark_run_resumed(&self, run_id: &str) -> AppResult<()> {
        let connection = self.lock()?;
        require_status(&connection, run_id, &[RunStatus::Paused], "resume")?;
        connection.execute(
            "UPDATE runs SET status = ?1, snapshot_json = NULL, pause_reasons_json = NULL WHERE id = ?2",
            params![RunStatus::Running, run_id],
        )?;
        Ok(())
    }

    /// Terminal state: `Succeeded` (with outputs), `Failed` (with error) or `Aborted`.
    pub fn finish_run(
        &self,
        run_id: &str,
        status: RunStatus,
        outputs: Option<&serde_json::Value>,
        error_message: Option<&str>,
    ) -> AppResult<()> {
        if !is_terminal(status) {
            return Err(AppError::InvalidInput(format!("{} is not a terminal run status", status.as_db_text())));
        }
        let connection = self.lock()?;
        require_status(&connection, run_id, &[RunStatus::Running, RunStatus::Paused], "finish")?;
        // The snapshot is only needed to resume; a finished run drops it to save space.
        connection.execute(
            "UPDATE runs SET status = ?1, finished_at = ?2, outputs_json = ?3, error_message = ?4,
                 snapshot_json = NULL, pause_reasons_json = NULL
             WHERE id = ?5",
            params![status, now_rfc3339(), outputs.map(json_to_text), error_message, run_id],
        )?;
        Ok(())
    }

    /// The stored graphrt snapshot JSON of a paused run.
    pub fn get_run_snapshot(&self, run_id: &str) -> AppResult<String> {
        let connection = self.lock()?;
        let snapshot: Option<String> = connection
            .query_row("SELECT snapshot_json FROM runs WHERE id = ?1", [run_id], |row| row.get(0))
            .optional()?
            .ok_or_else(|| run_not_found(run_id))?;
        snapshot.ok_or_else(|| AppError::InvalidInput(format!("run {run_id} is not paused and has no snapshot")))
    }

    pub fn get_run(&self, run_id: &str) -> AppResult<Run> {
        let connection = self.lock()?;
        connection
            .query_row(&format!("SELECT {RUN_COLUMNS} FROM runs WHERE id = ?1"), [run_id], map_run_row)
            .optional()?
            .ok_or_else(|| run_not_found(run_id))
    }

    /// Runs matching the filter, newest first.
    pub fn list_runs(&self, filter: &RunFilter) -> AppResult<Vec<Run>> {
        let limit = resolve_limit(filter.limit)?;
        let connection = self.lock()?;
        // `?1 IS NULL OR …` keeps one static, fully parameterized query for every filter combination.
        let mut statement = connection.prepare(&format!(
            "SELECT {RUN_COLUMNS} FROM runs
             WHERE (?1 IS NULL OR agent_id = ?1) AND (?2 IS NULL OR status = ?2)
             ORDER BY started_at DESC, rowid DESC
             LIMIT ?3"
        ))?;
        let runs = statement
            .query_map(params![filter.agent_id, filter.status, limit], map_run_row)?
            .collect::<Result<Vec<_>, _>>()?;
        Ok(runs)
    }

    /// Events of a run in `seq` order.
    pub fn list_run_events(&self, run_id: &str) -> AppResult<Vec<RunEventRecord>> {
        let connection = self.lock()?;
        fetch_run_status(&connection, run_id)?;
        let mut statement = connection.prepare(
            "SELECT run_id, seq, event_json, created_at FROM run_events
             WHERE run_id = ?1 ORDER BY seq ASC",
        )?;
        let events = statement.query_map([run_id], map_event_row)?.collect::<Result<Vec<_>, _>>()?;
        Ok(events)
    }

    /// Whether `run_id` has a step that failed in its events (`node_failed`, handled or not): the cheap way to leave out the runs
    /// that cannot be partial before their events are read.
    pub fn run_has_failed_node(&self, run_id: &str) -> AppResult<bool> {
        let connection = self.lock()?;
        let found: Option<i64> = connection
            .query_row(
                "SELECT 1 FROM run_events WHERE run_id = ?1 AND event_json LIKE '%\"type\":\"node_failed\"%' LIMIT 1",
                [run_id],
                |row| row.get(0),
            )
            .optional()?;
        Ok(found.is_some())
    }

    /// Every run started at or after `since` (RFC 3339, UTC as written by
    /// [`now_rfc3339`]), optionally of one agent, newest first. Not limited:
    /// callers pass a bounded window such as the last 7 days.
    pub fn list_runs_started_since(&self, since: &str, agent_id: Option<&str>) -> AppResult<Vec<Run>> {
        let connection = self.lock()?;
        // Every `started_at` comes from `now_rfc3339` (same UTC format), so text order is time order.
        let mut statement = connection.prepare(&format!(
            "SELECT {RUN_COLUMNS} FROM runs
             WHERE started_at >= ?1 AND (?2 IS NULL OR agent_id = ?2)
             ORDER BY started_at DESC, rowid DESC"
        ))?;
        let runs = statement.query_map(params![since, agent_id], map_run_row)?.collect::<Result<Vec<_>, _>>()?;
        Ok(runs)
    }

    /// Runs started in `[since, until)` (RFC 3339 UTC as written by [`now_rfc3339`])
    /// by `trigger`, oldest first. For the Scheduler's past-run blocks, so callers
    /// pass a bounded window (one week).
    pub fn list_runs_started_between(&self, since: &str, until: &str, trigger: RunTrigger) -> AppResult<Vec<Run>> {
        let connection = self.lock()?;
        let mut statement = connection.prepare(&format!(
            "SELECT {RUN_COLUMNS} FROM runs
             WHERE started_at >= ?1 AND started_at < ?2 AND \"trigger\" = ?3
             ORDER BY started_at ASC, rowid ASC"
        ))?;
        let runs = statement.query_map(params![since, until, trigger], map_run_row)?.collect::<Result<Vec<_>, _>>()?;
        Ok(runs)
    }

    /// How many runs started by `trigger` are in status `Running` right now
    /// (paused runs wait for the user and are not counted).
    pub fn count_running_runs(&self, trigger: RunTrigger) -> AppResult<usize> {
        let connection = self.lock()?;
        let count: i64 = connection.query_row(
            "SELECT COUNT(*) FROM runs WHERE status = ?1 AND \"trigger\" = ?2",
            params![RunStatus::Running, trigger],
            |row| row.get(0),
        )?;
        Ok(usize::try_from(count).unwrap_or(0))
    }

    /// Whether a run of `agent_id` is in status `Running` right now (a paused run is not: it
    /// opens the agent's files again when it resumes).
    pub fn has_running_run_of(&self, agent_id: &str) -> AppResult<bool> {
        let connection = self.lock()?;
        let count: i64 = connection.query_row(
            "SELECT COUNT(*) FROM runs WHERE status = ?1 AND agent_id = ?2",
            params![RunStatus::Running, agent_id],
            |row| row.get(0),
        )?;
        Ok(count > 0)
    }

    /// The runs that are not finished (running or paused), each with the time that tells how
    /// long it has waited (`plugins::auto_update`): for a paused run when it paused (its last
    /// `run_paused` event, else its start: a pause stored without its event), for a running
    /// run its start. The time is the stored RFC 3339 text, unchecked.
    pub fn unfinished_runs(&self) -> AppResult<Vec<UnfinishedRun>> {
        let connection = self.lock()?;
        let mut statement = connection.prepare(
            "SELECT id, status, CASE WHEN status = ?2 THEN COALESCE(
                 (SELECT paused.created_at FROM run_events AS paused
                  WHERE paused.run_id = runs.id AND json_extract(paused.event_json, '$.type') = 'run_paused'
                  ORDER BY paused.seq DESC LIMIT 1),
                 started_at) ELSE started_at END
             FROM runs WHERE status IN (?1, ?2) ORDER BY started_at ASC, rowid ASC",
        )?;
        let runs = statement
            .query_map(params![RunStatus::Running, RunStatus::Paused], |row| {
                Ok(UnfinishedRun { id: row.get(0)?, status: row.get(1)?, since: row.get(2)? })
            })?
            .collect::<Result<Vec<_>, _>>()?;
        Ok(runs)
    }

    /// [`Self::append_run_event`] with the time it is stored at given (tests of waiting runs).
    #[cfg(test)]
    pub(crate) fn append_run_event_at(
        &self,
        run_id: &str,
        event: &serde_json::Value,
        created_at: &str,
    ) -> AppResult<i64> {
        let connection = self.lock()?;
        insert_run_event(&connection, run_id, event, created_at)
    }

    /// Runs left in `Running` by a crash or quit are marked `Failed` at start-up.
    ///
    /// Paused runs are left alone: their snapshot is persisted, so they remain resumable.
    pub fn fail_interrupted_runs(&self) -> AppResult<usize> {
        self.fail_interrupted_runs_with(None)
    }

    /// Like [`Self::fail_interrupted_runs`], for a start after the host stopped the app because the team
    /// used more than `memory_limit_mb`: the runs it cut off say so instead of "the app closed".
    pub fn fail_interrupted_runs_with(&self, memory_limit_mb: Option<u64>) -> AppResult<usize> {
        let message = memory_limit_mb.map_or_else(|| INTERRUPTED_RUN_MESSAGE.to_owned(), memory_stop_message);
        let connection = self.lock()?;
        let failed_count = connection.execute(
            "UPDATE runs SET status = ?1, finished_at = ?2, error_message = ?3, snapshot_json = NULL
             WHERE status = ?4",
            params![RunStatus::Failed, now_rfc3339(), message, RunStatus::Running],
        )?;
        Ok(failed_count)
    }

    /// Deletes the event logs of runs that finished more than `older_than_days`
    /// days ago; returns how many events were deleted. The run rows (status,
    /// outputs, error) are kept.
    ///
    /// Only finished runs (`Succeeded`, `Failed`, `Aborted`) are pruned, and
    /// always their whole log: running and paused runs keep every event however
    /// old, since a paused run can be resumed at any time.
    ///
    /// # Errors
    /// `InvalidInput` when `older_than_days` is 0.
    pub fn prune_old_run_events(&self, older_than_days: u32) -> AppResult<usize> {
        if older_than_days == 0 {
            return Err(AppError::InvalidInput("run event retention must be at least 1 day".into()));
        }
        let cutoff = (chrono::Utc::now() - chrono::Duration::days(i64::from(older_than_days))).to_rfc3339();
        let connection = self.lock()?;
        // `finished_at` is RFC 3339 UTC like `cutoff`, so text order is time order.
        let deleted_count = connection.execute(
            "DELETE FROM run_events WHERE run_id IN (
                 SELECT id FROM runs
                 WHERE status IN (?1, ?2, ?3) AND finished_at IS NOT NULL AND finished_at < ?4
             )",
            params![RunStatus::Succeeded, RunStatus::Failed, RunStatus::Aborted, cutoff],
        )?;
        Ok(deleted_count)
    }
}

fn is_terminal(status: RunStatus) -> bool {
    matches!(status, RunStatus::Succeeded | RunStatus::Failed | RunStatus::Aborted)
}

/// A run that is running or paused, see [`Database::unfinished_runs`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UnfinishedRun {
    pub id: String,
    pub status: RunStatus,
    /// When a paused run paused (else when it started), RFC 3339 as stored.
    pub since: String,
}

fn resolve_limit(requested_limit: Option<i64>) -> AppResult<i64> {
    match requested_limit {
        None => Ok(DEFAULT_RUN_LIST_LIMIT),
        Some(limit) if limit < 1 => {
            Err(AppError::InvalidInput(format!("run list limit must be at least 1, got {limit}")))
        }
        Some(limit) => Ok(limit.min(MAX_RUN_LIST_LIMIT)),
    }
}

fn run_not_found(run_id: &str) -> AppError {
    AppError::NotFound(format!("run {run_id}"))
}

/// Inserts one event with the next `seq` of the run. The `run_events.run_id` foreign key
/// checks that the run exists, so no separate status read is needed per event.
fn insert_run_event(
    connection: &Connection,
    run_id: &str,
    event: &serde_json::Value,
    created_at: &str,
) -> AppResult<i64> {
    // Computing seq inside the INSERT keeps it atomic in a single statement;
    // the connection mutex plus the (run_id, seq) primary key rule out duplicates.
    let inserted = connection
        .prepare_cached(
            "INSERT INTO run_events (run_id, seq, event_json, created_at)
             SELECT ?1, COALESCE(MAX(seq), 0) + 1, ?2, ?3 FROM run_events WHERE run_id = ?1
             RETURNING seq",
        )?
        .query_row(params![run_id, json_to_text(event), created_at], |row| row.get(0));
    match inserted {
        Ok(seq) => Ok(seq),
        Err(error) if is_foreign_key_violation(&error) => Err(run_not_found(run_id)),
        Err(error) => Err(error.into()),
    }
}

fn is_foreign_key_violation(error: &rusqlite::Error) -> bool {
    matches!(
        error,
        rusqlite::Error::SqliteFailure(failure, _)
            if failure.extended_code == rusqlite::ffi::SQLITE_CONSTRAINT_FOREIGNKEY
    )
}

fn fetch_run_status(connection: &Connection, run_id: &str) -> AppResult<RunStatus> {
    connection
        .query_row("SELECT status FROM runs WHERE id = ?1", [run_id], |row| row.get(0))
        .optional()?
        .ok_or_else(|| run_not_found(run_id))
}

/// Fails with `InvalidInput` unless the run is in one of `allowed_statuses`.
fn require_status(
    connection: &Connection,
    run_id: &str,
    allowed_statuses: &[RunStatus],
    action: &str,
) -> AppResult<()> {
    let current_status = fetch_run_status(connection, run_id)?;
    if allowed_statuses.contains(&current_status) {
        return Ok(());
    }
    Err(AppError::InvalidInput(format!("cannot {action} run {run_id}: it is {}", current_status.as_db_text())))
}

pub(super) fn map_run_row(row: &Row<'_>) -> rusqlite::Result<Run> {
    Ok(Run {
        id: row.get("id")?,
        agent_id: row.get("agent_id")?,
        agent_version: row.get("agent_version")?,
        trigger: row.get("trigger")?,
        status: row.get("status")?,
        started_at: row.get("started_at")?,
        finished_at: row.get("finished_at")?,
        outputs: optional_json_column(row, "outputs_json")?,
        error_message: row.get("error_message")?,
        error_type: row.get::<_, Option<String>>("error_type")?.filter(|error_type| !error_type.is_empty()),
        pause_reasons: optional_json_column(row, "pause_reasons_json")?,
    })
}

pub(super) fn map_event_row(row: &Row<'_>) -> rusqlite::Result<RunEventRecord> {
    Ok(RunEventRecord {
        run_id: row.get("run_id")?,
        seq: row.get("seq")?,
        event: json_column(row, "event_json")?,
        created_at: row.get("created_at")?,
    })
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;
    use crate::storage::test_support::{create_test_agent, test_database};

    fn start_run(database: &Database) -> Run {
        let agent = create_test_agent(database, "Runner");
        database.insert_run(&agent.id, 1, RunTrigger::Manual).unwrap()
    }

    #[test]
    fn insert_run_starts_running() {
        let database = test_database();
        let run = start_run(&database);
        assert_eq!(run.status, RunStatus::Running);
        assert!(run.finished_at.is_none());
        assert_eq!(database.get_run(&run.id).unwrap(), run);
    }

    #[test]
    fn insert_run_requires_existing_agent_and_valid_version() {
        let database = test_database();
        assert!(matches!(database.insert_run("ghost", 1, RunTrigger::Test), Err(AppError::NotFound(_))));
        let agent = create_test_agent(&database, "Runner");
        assert!(matches!(database.insert_run(&agent.id, 0, RunTrigger::Test), Err(AppError::InvalidInput(_))));
    }

    #[test]
    fn events_get_increasing_seq_per_run() {
        let database = test_database();
        let first_run = start_run(&database);
        let second_run = start_run(&database);
        for index in 0..3 {
            let seq = database.append_run_event(&first_run.id, &json!({"index": index})).unwrap();
            assert_eq!(seq, index + 1);
        }
        assert_eq!(database.append_run_event(&second_run.id, &json!({})).unwrap(), 1);

        let events = database.list_run_events(&first_run.id).unwrap();
        let seqs: Vec<i64> = events.iter().map(|event| event.seq).collect();
        assert_eq!(seqs, [1, 2, 3]);
        assert_eq!(events[2].event, json!({"index": 2}));
        assert_eq!(database.list_run_events(&second_run.id).unwrap().len(), 1);
    }

    #[test]
    fn concurrent_appends_never_duplicate_seq() {
        let database = std::sync::Arc::new(test_database());
        let run = start_run(&database);
        let workers: Vec<_> = (0..4)
            .map(|_| {
                let database = database.clone();
                let run_id = run.id.clone();
                std::thread::spawn(move || {
                    for _ in 0..25 {
                        database.append_run_event(&run_id, &json!({})).unwrap();
                    }
                })
            })
            .collect();
        for worker in workers {
            worker.join().unwrap();
        }
        let seqs: Vec<i64> = database.list_run_events(&run.id).unwrap().iter().map(|event| event.seq).collect();
        assert_eq!(seqs, (1..=100).collect::<Vec<i64>>());
    }

    #[test]
    fn batched_events_continue_the_sequence() {
        let database = test_database();
        let run = start_run(&database);
        assert_eq!(database.append_run_event(&run.id, &json!({"index": 0})).unwrap(), 1);
        let seqs = database.append_run_events(&run.id, &[json!({"index": 1}), json!({"index": 2})]).unwrap();
        assert_eq!(seqs, [2, 3]);
        assert!(database.append_run_events(&run.id, &[]).unwrap().is_empty());
        let stored: Vec<serde_json::Value> =
            database.list_run_events(&run.id).unwrap().into_iter().map(|record| record.event).collect();
        assert_eq!(stored, [json!({"index": 0}), json!({"index": 1}), json!({"index": 2})]);
    }

    #[test]
    fn a_batch_for_a_missing_run_stores_nothing() {
        let database = test_database();
        let result = database.append_run_events("ghost", &[json!({}), json!({})]);
        assert!(matches!(result, Err(AppError::NotFound(_))));
    }

    #[test]
    fn paused_runs_are_listed_oldest_first() {
        let database = test_database();
        let first = start_run(&database);
        let running = start_run(&database);
        let second = start_run(&database);
        database.mark_run_paused(&first.id, "{}", &json!([])).unwrap();
        database.mark_run_paused(&second.id, "{}", &json!([{"kind": "human_input"}])).unwrap();
        let paused: Vec<String> = database.list_paused_runs().unwrap().into_iter().map(|run| run.id).collect();
        assert_eq!(paused, [first.id, second.id]);
        assert!(!paused.contains(&running.id));
    }

    #[test]
    fn paused_runs_are_read_through_the_status_index() {
        let database = test_database();
        let connection = database.lock().unwrap();
        let plan: Vec<String> = connection
            .prepare(&format!("EXPLAIN QUERY PLAN SELECT {RUN_COLUMNS} FROM runs WHERE status = 'paused'"))
            .unwrap()
            .query_map([], |row| row.get::<_, String>(3))
            .unwrap()
            .collect::<Result<_, _>>()
            .unwrap();
        assert!(plan.iter().any(|step| step.contains("runs_by_status")), "{plan:?}");
    }

    #[test]
    fn events_for_missing_run_are_not_found() {
        let database = test_database();
        assert!(matches!(database.append_run_event("ghost", &json!({})), Err(AppError::NotFound(_))));
        assert!(matches!(database.list_run_events("ghost"), Err(AppError::NotFound(_))));
    }

    #[test]
    fn paused_then_resumed_then_succeeded() {
        let database = test_database();
        let run = start_run(&database);
        let reasons = json!([{"kind": "approval", "node": "send_email"}]);
        database.mark_run_paused(&run.id, r#"{"state": 1}"#, &reasons).unwrap();

        let paused = database.get_run(&run.id).unwrap();
        assert_eq!(paused.status, RunStatus::Paused);
        assert_eq!(paused.pause_reasons, Some(reasons));
        assert_eq!(database.get_run_snapshot(&run.id).unwrap(), r#"{"state": 1}"#);

        database.mark_run_resumed(&run.id).unwrap();
        let resumed = database.get_run(&run.id).unwrap();
        assert_eq!(resumed.status, RunStatus::Running);
        assert!(resumed.pause_reasons.is_none());
        assert!(matches!(database.get_run_snapshot(&run.id), Err(AppError::InvalidInput(_))));

        database.finish_run(&run.id, RunStatus::Succeeded, Some(&json!({"sent": true})), None).unwrap();
        let finished = database.get_run(&run.id).unwrap();
        assert_eq!(finished.status, RunStatus::Succeeded);
        assert_eq!(finished.outputs, Some(json!({"sent": true})));
        assert!(finished.finished_at.is_some());
    }

    #[test]
    fn invalid_transitions_are_rejected() {
        let database = test_database();
        let run = start_run(&database);
        assert!(matches!(database.mark_run_resumed(&run.id), Err(AppError::InvalidInput(_))));
        assert!(matches!(database.mark_run_paused(&run.id, "not json", &json!([])), Err(AppError::InvalidInput(_))));
        assert!(matches!(database.finish_run(&run.id, RunStatus::Paused, None, None), Err(AppError::InvalidInput(_))));

        database.finish_run(&run.id, RunStatus::Aborted, None, None).unwrap();
        // A late success from a racing task must not overwrite the abort.
        assert!(matches!(
            database.finish_run(&run.id, RunStatus::Succeeded, None, None),
            Err(AppError::InvalidInput(_))
        ));
        assert!(matches!(database.mark_run_paused(&run.id, "{}", &json!([])), Err(AppError::InvalidInput(_))));
        assert_eq!(database.get_run(&run.id).unwrap().status, RunStatus::Aborted);
    }

    #[test]
    fn paused_run_can_be_aborted_and_drops_snapshot() {
        let database = test_database();
        let run = start_run(&database);
        database.mark_run_paused(&run.id, "{}", &json!([])).unwrap();
        database.finish_run(&run.id, RunStatus::Aborted, None, None).unwrap();
        let aborted = database.get_run(&run.id).unwrap();
        assert_eq!(aborted.status, RunStatus::Aborted);
        assert!(aborted.pause_reasons.is_none());
        assert!(matches!(database.get_run_snapshot(&run.id), Err(AppError::InvalidInput(_))));
    }

    #[test]
    fn failed_run_keeps_error_message() {
        let database = test_database();
        let run = start_run(&database);
        database.finish_run(&run.id, RunStatus::Failed, None, Some("model timed out")).unwrap();
        let failed = database.get_run(&run.id).unwrap();
        assert_eq!(failed.error_message.as_deref(), Some("model timed out"));
        assert!(failed.outputs.is_none());
    }

    #[test]
    fn a_failed_run_reads_its_error_kind_from_the_run_failed_event() {
        let database = test_database();
        let run = start_run(&database);
        database
            .append_run_event(&run.id, &json!({"type": "node_failed", "node_id": "pdf", "error_type": "invalid_input"}))
            .unwrap();
        database
            .append_run_event(
                &run.id,
                &json!({"type": "run_failed", "error": "amount", "error_type": "setup_required"}),
            )
            .unwrap();
        database.finish_run(&run.id, RunStatus::Failed, None, Some("amount")).unwrap();
        assert_eq!(database.get_run(&run.id).unwrap().error_type.as_deref(), Some("setup_required"));
        let listed = database.list_runs(&RunFilter::default()).unwrap();
        assert_eq!(listed[0].error_type.as_deref(), Some("setup_required"));

        let without_event = start_run(&database);
        database.finish_run(&without_event.id, RunStatus::Failed, None, Some("lost")).unwrap();
        assert!(database.get_run(&without_event.id).unwrap().error_type.is_none());

        let succeeded = start_run(&database);
        database.append_run_event(&succeeded.id, &json!({"type": "run_failed", "error_type": "timeout"})).unwrap();
        database.finish_run(&succeeded.id, RunStatus::Succeeded, None, None).unwrap();
        assert!(database.get_run(&succeeded.id).unwrap().error_type.is_none(), "only failed runs carry a kind");
    }

    #[test]
    fn missing_run_is_not_found() {
        let database = test_database();
        assert!(matches!(database.get_run("ghost"), Err(AppError::NotFound(_))));
        assert!(matches!(database.get_run_snapshot("ghost"), Err(AppError::NotFound(_))));
        assert!(matches!(database.mark_run_resumed("ghost"), Err(AppError::NotFound(_))));
        assert!(matches!(database.mark_run_paused("ghost", "{}", &json!([])), Err(AppError::NotFound(_))));
        assert!(matches!(database.finish_run("ghost", RunStatus::Failed, None, None), Err(AppError::NotFound(_))));
    }

    #[test]
    fn interrupted_running_runs_fail_but_paused_runs_survive() {
        let database = test_database();
        let running = start_run(&database);
        let paused = start_run(&database);
        let succeeded = start_run(&database);
        database.mark_run_paused(&paused.id, r#"{"keep": true}"#, &json!([])).unwrap();
        database.finish_run(&succeeded.id, RunStatus::Succeeded, Some(&json!({})), None).unwrap();

        assert_eq!(database.fail_interrupted_runs().unwrap(), 1);

        let failed = database.get_run(&running.id).unwrap();
        assert_eq!(failed.status, RunStatus::Failed);
        assert_eq!(failed.error_message.as_deref(), Some(INTERRUPTED_RUN_MESSAGE));
        assert!(failed.finished_at.is_some());
        assert_eq!(database.get_run(&paused.id).unwrap().status, RunStatus::Paused);
        assert_eq!(database.get_run_snapshot(&paused.id).unwrap(), r#"{"keep": true}"#);
        assert_eq!(database.get_run(&succeeded.id).unwrap().status, RunStatus::Succeeded);
        assert_eq!(database.fail_interrupted_runs().unwrap(), 0);
    }

    #[test]
    fn runs_cut_off_by_a_memory_stop_say_the_limit() {
        let database = test_database();
        let running = start_run(&database);
        assert_eq!(database.fail_interrupted_runs_with(Some(1024)).unwrap(), 1);
        let message = database.get_run(&running.id).unwrap().error_message.unwrap();
        assert_eq!(memory_stop_limit(&message), Some(1024));
        assert_eq!(memory_stop_limit(INTERRUPTED_RUN_MESSAGE), None);
        assert_eq!(
            memory_stop_limit(
                "The team's memory was full (limit lots MB) and the app was stopped while this run was in progress"
            ),
            None
        );
    }

    fn set_finished_at(database: &Database, run_id: &str, days_ago: i64) {
        let finished_at = (chrono::Utc::now() - chrono::Duration::days(days_ago)).to_rfc3339();
        database
            .lock()
            .unwrap()
            .execute("UPDATE runs SET finished_at = ?1 WHERE id = ?2", params![finished_at, run_id])
            .unwrap();
    }

    #[test]
    fn prune_deletes_only_logs_of_runs_finished_before_the_cutoff() {
        let database = test_database();
        let old_finished = start_run(&database);
        let recent_finished = start_run(&database);
        let old_paused = start_run(&database);
        let running = start_run(&database);
        for run in [&old_finished, &recent_finished, &old_paused, &running] {
            database.append_run_event(&run.id, &json!({"type": "run_started"})).unwrap();
            database.append_run_event(&run.id, &json!({"type": "node_started"})).unwrap();
        }
        database.finish_run(&old_finished.id, RunStatus::Succeeded, Some(&json!({})), None).unwrap();
        set_finished_at(&database, &old_finished.id, 31);
        database.finish_run(&recent_finished.id, RunStatus::Failed, None, Some("boom")).unwrap();
        set_finished_at(&database, &recent_finished.id, 29);
        database.mark_run_paused(&old_paused.id, "{}", &json!([])).unwrap();

        assert_eq!(database.prune_old_run_events(30).unwrap(), 2);

        assert!(database.list_run_events(&old_finished.id).unwrap().is_empty());
        assert_eq!(database.get_run(&old_finished.id).unwrap().status, RunStatus::Succeeded);
        for kept in [&recent_finished, &old_paused, &running] {
            assert_eq!(database.list_run_events(&kept.id).unwrap().len(), 2);
        }
        assert_eq!(database.prune_old_run_events(30).unwrap(), 0);
        assert!(matches!(database.prune_old_run_events(0), Err(AppError::InvalidInput(_))));
    }

    #[test]
    fn list_runs_filters_orders_and_limits() {
        let database = test_database();
        let agent = create_test_agent(&database, "A");
        let other_agent = create_test_agent(&database, "B");
        let oldest = database.insert_run(&agent.id, 1, RunTrigger::Manual).unwrap();
        let middle = database.insert_run(&other_agent.id, 1, RunTrigger::Schedule).unwrap();
        let newest = database.insert_run(&agent.id, 1, RunTrigger::Test).unwrap();
        database.finish_run(&oldest.id, RunStatus::Succeeded, None, None).unwrap();

        let ids = |runs: Vec<Run>| runs.into_iter().map(|run| run.id).collect::<Vec<_>>();
        assert_eq!(
            ids(database.list_runs(&RunFilter::default()).unwrap()),
            [newest.id.clone(), middle.id.clone(), oldest.id.clone()]
        );
        let by_agent = RunFilter { agent_id: Some(agent.id.clone()), ..RunFilter::default() };
        assert_eq!(ids(database.list_runs(&by_agent).unwrap()), [newest.id.clone(), oldest.id.clone()]);
        let by_status = RunFilter { status: Some(RunStatus::Running), ..RunFilter::default() };
        assert_eq!(ids(database.list_runs(&by_status).unwrap()), [newest.id.clone(), middle.id]);
        let both = RunFilter { agent_id: Some(agent.id), status: Some(RunStatus::Succeeded), limit: None };
        assert_eq!(ids(database.list_runs(&both).unwrap()), [oldest.id]);
        let limited = RunFilter { limit: Some(1), ..RunFilter::default() };
        assert_eq!(ids(database.list_runs(&limited).unwrap()), [newest.id]);
    }

    #[test]
    fn list_runs_started_since_filters_by_time_and_agent() {
        let database = test_database();
        let agent = create_test_agent(&database, "A");
        let other_agent = create_test_agent(&database, "B");
        let old_run = database.insert_run(&agent.id, 1, RunTrigger::Manual).unwrap();
        let recent_run = database.insert_run(&agent.id, 1, RunTrigger::Manual).unwrap();
        let other_run = database.insert_run(&other_agent.id, 1, RunTrigger::Manual).unwrap();
        database
            .lock()
            .unwrap()
            .execute("UPDATE runs SET started_at = '2020-01-01T00:00:00+00:00' WHERE id = ?1", [&old_run.id])
            .unwrap();
        let since = "2021-01-01T00:00:00+00:00";

        let ids = |runs: Vec<Run>| runs.into_iter().map(|run| run.id).collect::<Vec<_>>();
        assert_eq!(ids(database.list_runs_started_since(since, None).unwrap()), [other_run.id, recent_run.id.clone()]);
        assert_eq!(ids(database.list_runs_started_since(since, Some(&agent.id)).unwrap()), [recent_run.id]);
        assert!(database.list_runs_started_since(since, Some("ghost")).unwrap().is_empty());
    }

    #[test]
    fn list_runs_started_between_keeps_the_window_and_trigger() {
        let database = test_database();
        let agent = create_test_agent(&database, "A");
        let set_started_at = |run_id: &str, started_at: &str| {
            database
                .lock()
                .unwrap()
                .execute("UPDATE runs SET started_at = ?1 WHERE id = ?2", [started_at, run_id])
                .unwrap();
        };
        let before = database.insert_run(&agent.id, 1, RunTrigger::Schedule).unwrap();
        let monday = database.insert_run(&agent.id, 1, RunTrigger::Schedule).unwrap();
        let tuesday = database.insert_run(&agent.id, 1, RunTrigger::Schedule).unwrap();
        let manual = database.insert_run(&agent.id, 1, RunTrigger::Manual).unwrap();
        let after = database.insert_run(&agent.id, 1, RunTrigger::Schedule).unwrap();
        set_started_at(&before.id, "2026-11-15T23:59:59+00:00");
        set_started_at(&monday.id, "2026-11-16T02:00:00.5+00:00");
        set_started_at(&tuesday.id, "2026-11-17T02:00:00+00:00");
        set_started_at(&manual.id, "2026-11-17T03:00:00+00:00");
        set_started_at(&after.id, "2026-11-23T00:00:00+00:00");

        let runs = database
            .list_runs_started_between("2026-11-16T00:00:00+00:00", "2026-11-23T00:00:00+00:00", RunTrigger::Schedule)
            .unwrap();
        let ids: Vec<String> = runs.into_iter().map(|run| run.id).collect();
        assert_eq!(ids, [monday.id, tuesday.id]);
    }

    #[test]
    fn unfinished_runs_say_since_when_a_paused_run_waits() {
        let database = test_database();
        let agent = create_test_agent(&database, "Waiter");
        let paused = database.insert_run(&agent.id, 1, RunTrigger::Manual).unwrap();
        database.append_run_event_at(&paused.id, &json!({"type": "run_paused"}), "2026-12-01T00:00:00+00:00").unwrap();
        database.append_run_event_at(&paused.id, &json!({"type": "run_resumed"}), "2026-12-02T00:00:00+00:00").unwrap();
        database.append_run_event_at(&paused.id, &json!({"type": "run_paused"}), "2026-12-19T00:00:00+00:00").unwrap();
        database.mark_run_paused(&paused.id, "{}", &json!([])).unwrap();
        let without_event = database.insert_run(&agent.id, 1, RunTrigger::Manual).unwrap();
        database.mark_run_paused(&without_event.id, "{}", &json!([])).unwrap();
        let running = database.insert_run(&agent.id, 1, RunTrigger::Schedule).unwrap();
        let done = database.insert_run(&agent.id, 1, RunTrigger::Manual).unwrap();
        database.finish_run(&done.id, RunStatus::Succeeded, None, None).unwrap();

        let runs = database.unfinished_runs().unwrap();
        let found = |id: &str| runs.iter().find(|run| run.id == id).cloned();
        assert_eq!(runs.len(), 3);
        let paused = found(&paused.id).unwrap();
        assert_eq!((paused.status, paused.since.as_str()), (RunStatus::Paused, "2026-12-19T00:00:00+00:00"));
        assert_eq!(found(&without_event.id).unwrap().since, without_event.started_at);
        assert_eq!(found(&running.id).unwrap().status, RunStatus::Running);
        assert!(found(&done.id).is_none());
    }

    #[test]
    fn count_running_runs_counts_only_running_runs_of_the_trigger() {
        let database = test_database();
        let agent = create_test_agent(&database, "A");
        let running = database.insert_run(&agent.id, 1, RunTrigger::Schedule).unwrap();
        let finished = database.insert_run(&agent.id, 1, RunTrigger::Schedule).unwrap();
        let paused = database.insert_run(&agent.id, 1, RunTrigger::Schedule).unwrap();
        database.insert_run(&agent.id, 1, RunTrigger::Manual).unwrap();
        database.finish_run(&finished.id, RunStatus::Succeeded, None, None).unwrap();
        database.mark_run_paused(&paused.id, "{}", &json!([])).unwrap();
        assert_eq!(database.count_running_runs(RunTrigger::Schedule).unwrap(), 1);
        database.finish_run(&running.id, RunStatus::Failed, None, Some("boom")).unwrap();
        assert_eq!(database.count_running_runs(RunTrigger::Schedule).unwrap(), 0);
    }

    #[test]
    fn list_runs_limit_defaults_caps_and_validates() {
        assert_eq!(resolve_limit(None).unwrap(), 100);
        assert_eq!(resolve_limit(Some(5000)).unwrap(), 1000);
        assert_eq!(resolve_limit(Some(7)).unwrap(), 7);
        let database = test_database();
        let zero_limit = RunFilter { limit: Some(0), ..RunFilter::default() };
        assert!(matches!(database.list_runs(&zero_limit), Err(AppError::InvalidInput(_))));
    }
}
