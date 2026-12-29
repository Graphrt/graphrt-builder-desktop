//! The task that consumes one graphrt event stream (a start or a resume).
//!
//! For every event other than `node_chunk`: store the chunk still buffered (so
//! it precedes this event), persist the event, apply the status change a
//! terminal event implies, send it to the UI, then send `status_changed` if the
//! status moved. A `node_chunk` is sent to the UI at once but stored through
//! the [`ChunkBuffer`]; the task also wakes up at the buffer's deadline while
//! the stream is quiet. See [`super::RunEventPayload`] for the seq live chunks carry.
//!
//! The task unregisters from `active_runs` only after a terminal event and its
//! status are stored; see [`super::RunManager::abort_run`] for why.
//!
//! Storage errors are logged, never fatal: the task always tries to leave the
//! run `Paused` or terminal in the database.

use std::collections::HashMap;
use std::sync::Arc;

use futures::StreamExt;
use graphrt_core::{Event, RunStream};
use serde_json::{json, Value as Json};
use tokio::time::Instant;

use super::approval_pauses::PauseSettings;
use super::chunk_buffer::{ChunkBuffer, ChunkBufferLimits, ChunkPosition};
use super::{ActiveRuns, RunEventPayload, RunEventSink};
use crate::agent_graph::closing_models::{self, ClosedModelFailure};
use crate::storage::models::{AgentStatus, RunStatus, RunTrigger};
use crate::storage::Database;

/// Recorded when graphrt ends a stream without a terminal event (should not happen).
const MISSING_TERMINAL_EVENT_MESSAGE: &str = "The run stopped without reporting a result";

/// Everything a driver task needs; cheap to clone from the `RunManager`.
#[derive(Debug, Clone)]
pub(super) struct RunDriver {
    pub(super) db: Arc<Database>,
    pub(super) sink: Arc<dyn RunEventSink>,
    pub(super) active_runs: Arc<ActiveRuns>,
    pub(super) agent_id: String,
    pub(super) trigger: RunTrigger,
    pub(super) chunk_buffer_limits: ChunkBufferLimits,
    /// The flow's approval and agent steps, to enrich stored pause reasons.
    pub(super) pause_settings: Arc<PauseSettings>,
    /// Deadlines of the questions the run waited on before this resume (see `approval_pauses`).
    pub(super) carried_deadlines: Arc<HashMap<String, String>>,
    /// Notified after a pause is stored, so approval expiry sees its deadlines.
    pub(super) approval_wakeup: Arc<tokio::sync::Notify>,
    /// Today, for the closing dates of models (`crate::model_lifecycle::today`; tests set the day).
    pub(super) today: fn() -> chrono::NaiveDate,
}

/// State of one drive (one graphrt stream).
#[derive(Debug)]
struct DriveState {
    run_id: String,
    /// This task's entry in `active_runs`.
    drive_id: u64,
    /// Seq of the latest event this task stored (0 before the first). graphrt
    /// emits `run_started` first, so it is set before any chunk needs it.
    last_seq: i64,
    chunk_buffer: ChunkBuffer,
    reached_terminal_event: bool,
    /// The documents of the run, read the first time a model step of each fails: `""` for the run's own, else the
    /// helper agent or project workflow a frame names (`None` when it could not be read).
    flows: HashMap<String, Option<RunFlow>>,
    /// The step that ended the run failed because its vendor shut its model down.
    closed_failure: Option<ClosedModelFailure>,
}

/// One document of a run and where it comes from.
#[derive(Debug, Clone)]
struct RunFlow {
    yaml: String,
    /// A workflow of the agent's imported project (by name).
    project_workflow: Option<String>,
    /// A helper agent (by name).
    helper: Option<String>,
}

/// What the task does next.
enum NextStep {
    Handle(Box<Event>),
    StoreDueChunk,
    StreamEnded,
}

/// Waits for the next event, or for the buffered chunk's deadline if there is one.
async fn next_step(stream: &mut RunStream, chunk_deadline: Option<Instant>) -> NextStep {
    let into_step =
        |event: Option<Event>| event.map_or(NextStep::StreamEnded, |event| NextStep::Handle(Box::new(event)));
    let Some(chunk_deadline) = chunk_deadline else {
        return into_step(stream.next().await);
    };
    tokio::select! {
        event = stream.next() => into_step(event),
        () = tokio::time::sleep_until(chunk_deadline) => NextStep::StoreDueChunk,
    }
}

impl RunDriver {
    /// Drives `stream` to its end. `drive_id` is this task's entry in `active_runs`.
    pub(super) async fn drive(self, run_id: String, drive_id: u64, mut stream: RunStream) {
        let mut state = DriveState {
            run_id,
            drive_id,
            last_seq: 0,
            chunk_buffer: ChunkBuffer::new(self.chunk_buffer_limits),
            reached_terminal_event: false,
            flows: HashMap::new(),
            closed_failure: None,
        };
        loop {
            match next_step(&mut stream, state.chunk_buffer.deadline()).await {
                NextStep::Handle(event) => self.handle_event(&mut state, *event),
                NextStep::StoreDueChunk => {
                    let due_chunks = state.chunk_buffer.take_due(Instant::now());
                    self.store_events(&mut state, &due_chunks);
                }
                NextStep::StreamEnded => break,
            }
        }
        self.store_buffered_chunks(&mut state);
        self.active_runs.remove(&state.run_id, drive_id);
        if !state.reached_terminal_event {
            self.fail_run(&state.run_id, MISSING_TERMINAL_EVENT_MESSAGE);
        }
    }

    fn handle_event(&self, state: &mut DriveState, mut event: Event) {
        if matches!(event, Event::NodeChunk { .. }) {
            self.handle_chunk(state, &event);
            return;
        }
        let is_terminal = event.is_terminal();
        let closed_model = self.note_closed_model(state, &mut event);
        let mut event_json = event_to_json(&event);
        if let (Some(failure), Json::Object(object)) = (closed_model, &mut event_json) {
            object.insert("closed_model".into(), serde_json::to_value(failure).unwrap_or(Json::Null));
        }
        // The chunk still buffered precedes this event; both are stored in one transaction.
        let mut to_store = state.chunk_buffer.take_all();
        to_store.push(event_json.clone());
        self.store_events(state, &to_store);
        self.note_plugin_session_failure(&event);
        log_step_timeout(&state.run_id, &event);
        let new_status = self.apply_terminal_event(&state.run_id, event);
        let status = new_status.unwrap_or(RunStatus::Running);
        self.sink.send(self.payload(&state.run_id, state.last_seq, status, event_json));
        if let Some(status) = new_status {
            self.send_status_with_seq(&state.run_id, state.last_seq, status);
        }
        if is_terminal {
            state.reached_terminal_event = true;
            self.unregister_after_terminal_event(state, new_status);
        }
    }

    /// Sends the chunk live and buffers it for storage. The live payload carries
    /// the seq of the row that holds (or will hold) the chunk's text.
    fn handle_chunk(&self, state: &mut DriveState, event: &Event) {
        let event_json = event_to_json(event);
        let Some(pushed) = state.chunk_buffer.push(event, event_json.clone(), Instant::now()) else {
            return;
        };
        let stored_seqs = self.store_events(state, &pushed.ready);
        let chunk_seq = match pushed.position {
            ChunkPosition::Ready(index) => stored_seqs.get(index).copied().flatten().unwrap_or(state.last_seq),
            ChunkPosition::Pending(rows_ahead) => state.last_seq + 1 + i64::try_from(rows_ahead).unwrap_or(0),
        };
        self.sink.send(self.payload(&state.run_id, chunk_seq, RunStatus::Running, event_json));
    }

    /// A step that failed because the vendor shut its model down (the list and the date say so, never the provider's
    /// words; see `closing_models::closed_model_of_failure`): the step's and the run's failure become `model_closed`,
    /// with a plain sentence and `closed_model` (which model, since when, what to switch to, and the project workflow
    /// or helper agent it is in). A loop, an iteration or a `workflow` step that failed because of such a step says
    /// the same. Returns that, `None` for any other event.
    fn note_closed_model(&self, state: &mut DriveState, event: &mut Event) -> Option<ClosedModelFailure> {
        match event {
            Event::NodeFailed { frame, node_id, error, error_type, handled, .. }
                if error_type == "model_bad_request" || error_type == "price_missing" =>
            {
                let workflow = crate::run_budget::helper_of_frame(frame).unwrap_or_default().to_owned();
                let failure = self.flow_of(state, &workflow).and_then(|flow| {
                    let own =
                        closing_models::closed_model_of_failure(&flow.yaml, node_id, error_type, error, (self.today)());
                    let own = own.map(|failure| ClosedModelFailure {
                        workflow: flow.project_workflow.clone(),
                        helper: flow.helper.clone(),
                        ..failure
                    });
                    // A container (loop, iteration, a project's `workflow` step) fails with the kind of the step
                    // inside it that failed.
                    own.or_else(|| is_container(&flow.yaml, node_id).then(|| state.closed_failure.clone()).flatten())
                });
                if !*handled {
                    state.closed_failure = failure.clone();
                }
                let failure = failure?;
                *error = closing_models::closed_model_message(&failure, error);
                *error_type = closing_models::CLOSED_MODEL_ERROR_TYPE.to_owned();
                Some(failure)
            }
            // Any other failure that ends a step: the run's end is not explained by an earlier closed model.
            Event::NodeFailed { handled: false, .. } => {
                state.closed_failure = None;
                None
            }
            Event::RunFailed { error, error_type, .. }
                if error_type == "model_bad_request" || error_type == "price_missing" =>
            {
                let failure = state.closed_failure.clone()?;
                *error = closing_models::closed_model_message(&failure, error);
                *error_type = closing_models::CLOSED_MODEL_ERROR_TYPE.to_owned();
                Some(failure)
            }
            _ => None,
        }
    }

    /// The document of `workflow` in this run: the run's own version for `""`, else a workflow of its imported
    /// project with that name, else the helper agent with that id.
    fn flow_of(&self, state: &mut DriveState, workflow: &str) -> Option<RunFlow> {
        if !state.flows.contains_key(workflow) {
            let flow = self.db.get_run(&state.run_id).and_then(|run| {
                let agent = self.db.get_agent(&run.agent_id)?;
                let own = |yaml| RunFlow { yaml, project_workflow: None, helper: None };
                if workflow.is_empty() {
                    return super::preparation::flow_for_version(&self.db, &agent, run.agent_version).map(own);
                }
                let project = crate::projects::run_for_version(&self.db, &agent.id, run.agent_version)?;
                match project.and_then(|project| project.linked.into_iter().find(|(name, _)| name == workflow)) {
                    Some((name, yaml)) => Ok(RunFlow { yaml, project_workflow: Some(name), helper: None }),
                    None => self.db.get_agent(workflow).map(|helper| RunFlow {
                        yaml: helper.flow_yaml,
                        project_workflow: None,
                        helper: Some(helper.name),
                    }),
                }
            });
            let flow =
                flow.map_err(|error| log::warn!("could not read the workflow {workflow:?} of a run: {error}")).ok();
            state.flows.insert(workflow.to_owned(), flow);
        }
        state.flows.get(workflow).cloned().flatten()
    }

    /// Unregisters once the terminal event and its status are stored. An abort
    /// requested meanwhile only overrides a pause; a graphrt success or failure wins.
    fn unregister_after_terminal_event(&self, state: &DriveState, new_status: Option<RunStatus>) {
        let abort_requested = self.active_runs.remove(&state.run_id, state.drive_id);
        if abort_requested && new_status == Some(RunStatus::Paused) {
            if let Some(status) = self.finish(&state.run_id, RunStatus::Aborted, None, None) {
                self.send_status_with_seq(&state.run_id, state.last_seq, status);
            }
        }
    }

    fn store_buffered_chunks(&self, state: &mut DriveState) {
        let buffered_chunks = state.chunk_buffer.take_all();
        self.store_events(state, &buffered_chunks);
    }

    /// Persists the events in order (several in one transaction) and advances `last_seq`;
    /// returns each one's seq (`None` when storage failed, `last_seq` then unchanged).
    fn store_events(&self, state: &mut DriveState, events_json: &[Json]) -> Vec<Option<i64>> {
        let stored = match events_json {
            [] => return Vec::new(),
            [event_json] => self.db.append_run_event(&state.run_id, event_json).map(|seq| vec![seq]),
            _ => self.db.append_run_events(&state.run_id, events_json),
        };
        match stored {
            Ok(seqs) => {
                state.last_seq = seqs.last().copied().unwrap_or(state.last_seq);
                seqs.into_iter().map(Some).collect()
            }
            Err(error) => {
                log::warn!("could not store {} events of run {}: {error}", events_json.len(), state.run_id);
                vec![None; events_json.len()]
            }
        }
    }

    /// Records the status a terminal event implies. Returns the new status, or
    /// `None` for non-terminal events and when the database refused the change
    /// (e.g. the run was already aborted).
    fn apply_terminal_event(&self, run_id: &str, event: Event) -> Option<RunStatus> {
        match event {
            Event::RunPaused { reasons, snapshot } => self.record_pause(run_id, &reasons, &snapshot),
            Event::RunSucceeded { outputs, .. } => {
                let outputs_json = serde_json::to_value(&outputs).unwrap_or_else(|_| json!({}));
                let status = self.finish(run_id, RunStatus::Succeeded, Some(&outputs_json), None)?;
                self.mark_agent_tested();
                Some(status)
            }
            Event::RunFailed { error, .. } => self.finish(run_id, RunStatus::Failed, None, Some(&error)),
            Event::RunAborted { .. } => self.finish(run_id, RunStatus::Aborted, None, None),
            _ => None,
        }
    }

    /// Stores the snapshot and the pause reasons (with the desktop's deadlines and
    /// tool details, see `approval_pauses`); a snapshot that cannot be stored fails the run instead,
    /// since a paused run without a snapshot could never be resumed.
    fn record_pause(
        &self,
        run_id: &str,
        reasons: &[graphrt_core::event::PauseReason],
        snapshot: &graphrt_core::Snapshot,
    ) -> Option<RunStatus> {
        let stored = snapshot.to_json().map_err(crate::error::AppError::from).and_then(|snapshot_json| {
            let mut reasons_json = serde_json::to_value(reasons)?;
            self.pause_settings.enrich(&mut reasons_json, &self.carried_deadlines, chrono::Utc::now());
            self.db.mark_run_paused(run_id, &snapshot_json, &reasons_json)
        });
        match stored {
            Ok(()) => {
                self.approval_wakeup.notify_one();
                Some(RunStatus::Paused)
            }
            Err(error) => {
                log::warn!("could not store the pause of run {run_id}: {error}");
                self.finish(run_id, RunStatus::Failed, None, Some(&format!("could not save the paused run: {error}")))
            }
        }
    }

    fn finish(
        &self,
        run_id: &str,
        status: RunStatus,
        outputs: Option<&Json>,
        error_message: Option<&str>,
    ) -> Option<RunStatus> {
        match self.db.finish_run(run_id, status, outputs, error_message) {
            Ok(()) => Some(status),
            Err(error) => {
                log::warn!("could not record the end of run {run_id}: {error}");
                None
            }
        }
    }

    /// Marks the run failed (if it is still open) and tells the UI.
    pub(super) fn fail_run(&self, run_id: &str, message: &str) {
        if let Some(status) = self.finish(run_id, RunStatus::Failed, None, Some(message)) {
            self.send_status(run_id, status);
        }
    }

    /// A plugin step that failed because its account session is not linked (WhatsApp Web
    /// before the QR scan) marks that session not linked, so the builder asks to link it.
    fn note_plugin_session_failure(&self, event: &Event) {
        let Event::NodeFailed { node_id, error_type, .. } = event else { return };
        if !crate::plugins::session::is_session_error(error_type) {
            return;
        }
        let flow_yaml = match self.db.get_agent(&self.agent_id) {
            Ok(agent) => agent.flow_yaml,
            Err(error) => {
                log::warn!("could not read agent {} to check a failed step: {error}", self.agent_id);
                return;
            }
        };
        if let Some(node_kind) = crate::plugins::session::node_kind_in_flow(&flow_yaml, node_id) {
            crate::plugins::session::record_step_failure(&self.db, &node_kind, error_type);
        }
    }

    /// A successful test run promotes a `Draft` agent to `Tested`.
    fn mark_agent_tested(&self) {
        if self.trigger != RunTrigger::Test {
            return;
        }
        let promoted = self.db.get_agent(&self.agent_id).and_then(|agent| {
            if agent.status == AgentStatus::Draft {
                self.db.set_agent_status(&self.agent_id, AgentStatus::Tested)?;
            }
            Ok(())
        });
        if let Err(error) = promoted {
            log::warn!("could not mark agent {} as tested: {error}", self.agent_id);
        }
    }

    /// Sends `status_changed` with the seq of the run's latest stored event.
    pub(super) fn send_status(&self, run_id: &str, status: RunStatus) {
        let last_seq = match self.db.list_run_events(run_id) {
            Ok(events) => events.last().map_or(0, |event| event.seq),
            Err(error) => {
                log::warn!("could not read the events of run {run_id}: {error}");
                0
            }
        };
        self.send_status_with_seq(run_id, last_seq, status);
    }

    fn send_status_with_seq(&self, run_id: &str, seq: i64, status: RunStatus) {
        self.sink.send(self.payload(run_id, seq, status, json!({"type": "status_changed"})));
    }

    fn payload(&self, run_id: &str, seq: i64, status: RunStatus, event: Json) -> RunEventPayload {
        RunEventPayload { run_id: run_id.to_owned(), agent_id: self.agent_id.clone(), seq, status, event }
    }
}

/// The event as stored and sent to the UI. `run_paused` drops its snapshot:
/// the snapshot is kept once in the run row and is internal resume state.
fn event_to_json(event: &Event) -> Json {
    let mut event_json = match serde_json::to_value(event) {
        Ok(event_json) => event_json,
        Err(error) => {
            log::warn!("could not serialize a run event: {error}");
            return json!({"type": "unserializable_event", "error": error.to_string()});
        }
    };
    if let (Event::RunPaused { .. }, Some(fields)) = (event, event_json.as_object_mut()) {
        fields.remove("snapshot");
    }
    event_json
}

/// Writes a step that timed out to the log with graphrt's whole message: for a plugin it says
/// what the host saw (process running or exited, request written and flushed, last output,
/// stderr tail; graphrt-plugin `timeout-diagnosis`), so a timeout on a user's computer or in
/// CI can be explained from the log alone.
fn log_step_timeout(run_id: &str, event: &Event) {
    if let Event::NodeFailed { node_id, error, error_type, handled, .. } = event {
        if error_type == "timeout" {
            log::warn!("run {run_id}: step {node_id} timed out (handled: {handled}): {error}");
        }
    }
}

/// Whether step `node_id` of `flow_yaml` is a container (its failure is the failure of a step inside it).
fn is_container(flow_yaml: &str, node_id: &str) -> bool {
    let Ok(document) = serde_saphyr::from_str::<Json>(flow_yaml) else { return false };
    let nodes = document.pointer("/graph/nodes").or_else(|| document.pointer("/workflow/graph/nodes"));
    nodes.and_then(Json::as_array).is_some_and(|nodes| {
        nodes.iter().any(|node| {
            node.get("id").and_then(Json::as_str) == Some(node_id)
                && matches!(node.get("type").and_then(Json::as_str), Some("iteration" | "loop" | "workflow"))
        })
    })
}
