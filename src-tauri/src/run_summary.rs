//! Plain-language summaries of runs for the Run result (07) and Home (09) screens.
//!
//! A [`RunSummary`] is derived from one stored run and its graphrt event log:
//! - duration from the run's `started_at` / `finished_at`;
//! - step counts from `node_succeeded` / `node_failed` / `node_skipped` events, ignoring
//!   bookkeeping nodes (`start`, `end`, `iteration-start`, `loop-start`, `loop-end`);
//! - approvals from `human-input` nodes' `node_succeeded` outputs (`action`), plus the
//!   human-input pause reasons still waiting on a paused run;
//! - model token usage summed over `node_succeeded.usage` of non-container nodes
//!   (iteration and loop nodes repeat their body's usage, so they are left out);
//! - the run output convention (see `agent_builder/guides/run_outputs.md`):
//!   `summary` → headline, `items` → items, numeric top-level outputs → counters.
//!
//! [`agent_run_stats`] gives each agent's last-7-days totals for the Home cards.

use std::collections::HashMap;

use chrono::{DateTime, Utc};
use serde::Serialize;
use serde_json::Value as Json;

use crate::error::AppResult;
use crate::run_files::{collect_run_files, RunFile};
use crate::storage::models::{Run, RunFilter, RunStatus};
use crate::storage::Database;
use crate::ui_blocks::{collect_run_visuals, RejectedVisual, RunVisual};

/// Node kinds that only mark structure; they are not steps the user would recognise.
const BOOKKEEPING_NODE_KINDS: &[&str] = &["start", "end", "iteration-start", "loop-start", "loop-end"];
/// Container nodes whose `usage` already includes every model call of their body.
const CONTAINER_NODE_KINDS: &[&str] = &["iteration", "loop"];
const HUMAN_INPUT_NODE_KIND: &str = "human-input";
const HUMAN_INPUT_PAUSE_KIND: &str = "human_input";
/// Human-input action ids that mean "no": the step after it does not happen.
const DECLINING_ACTION_IDS: &[&str] =
    &["skip", "reject", "cancel", "decline", "deny", "no", "stop", "ignore", "discard"];
/// The Home cards' "this week".
const STATS_WINDOW_DAYS: i64 = 7;

/// Steps that finished, by outcome.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct StepCounts {
    pub succeeded: u32,
    pub failed: u32,
    pub skipped: u32,
}

/// A step of a run that ended well that did not do all of its work: some of the items it went through failed (the run goes on
/// with the rest), or it sends and its failure was handled by the document. Item 378's uc07 saved a run whose five pages all
/// failed to load as a success ("Monitored 0 products"); the run status cannot say it (it has no room for it without a
/// migration), so it is read from the events the run already has.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PartialFailure {
    pub step_id: String,
    /// The step's title as the person sees it (its id when it has none).
    pub title: String,
    /// How many items (or runs of the step) failed.
    pub failed: u32,
    /// How many items the step went through (1 for a step that is not in an iteration).
    pub total: u32,
    /// The first error, short.
    pub first_error: String,
    /// The failure was handled by the document (`on_error`) and the run went on; an item that failed in an iteration is not.
    pub handled: bool,
    /// The steps that failed (inside the iteration, or the step itself): for the builder, which checks whether a made-up
    /// model answer could be the cause. Not part of the summary the screens read.
    #[serde(skip)]
    pub failed_steps: Vec<String>,
}

/// Longest error text kept in a [`PartialFailure`].
const PARTIAL_ERROR_CHARS: usize = 200;

/// Answers given to "ask me first" steps.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ApprovalCounts {
    pub approved: u32,
    pub skipped: u32,
    /// Questions a paused run is waiting on right now.
    pub waiting: u32,
}

/// Model tokens used by the run (graphrt `Usage`).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct TokenUsage {
    pub prompt_tokens: u64,
    pub completion_tokens: u64,
    pub total_tokens: u64,
}

/// A numeric run output such as `messages_sent`.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct RunCounter {
    pub name: String,
    pub value: f64,
}

/// What screen 07 shows about one run. Keep `src/api/runSummaryTypes.ts` in sync.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct RunSummary {
    pub run_id: String,
    pub agent_id: String,
    pub status: RunStatus,
    pub started_at: String,
    pub finished_at: Option<String>,
    /// Wall-clock time from start to finish (including time waiting for the user); `None` until finished.
    pub duration_ms: Option<i64>,
    pub steps: StepCounts,
    /// What a run that succeeded did not finish: empty for any other status and for a run that did all of its work.
    pub partial: Vec<PartialFailure>,
    pub approvals: ApprovalCounts,
    /// `None` when no model call reported usage.
    pub usage: Option<TokenUsage>,
    /// The `summary` output: one plain sentence about what happened.
    pub headline: Option<String>,
    /// The `items` output: one object per thing processed (`name`/`title`, `status`, ...).
    pub items: Vec<Json>,
    /// Numeric top-level outputs, in output order.
    pub counters: Vec<RunCounter>,
    /// Cards, charts, tables and KPI tiles the run shows (see [`crate::ui_blocks`]).
    pub visuals: Vec<RunVisual>,
    /// Blocks that failed validation, shown as notices.
    pub rejected_visuals: Vec<RejectedVisual>,
    /// Files the run made that are still on this computer (see [`crate::run_files`]).
    pub files: Vec<RunFile>,
    pub error_message: Option<String>,
    /// The step that ended the run failed because its vendor shut its model down (`closed_model` of `run_failed`,
    /// see `engine::driver`): the screens say which model and what to switch to in the person's language.
    pub closed_model: Option<Json>,
    /// Tokens and money against the agent's spending limit; `None` before it is worked out.
    pub budget: Option<crate::run_budget::RunBudget>,
    /// The budget could not be worked out (the card says so instead of showing nothing).
    pub budget_unavailable: bool,
}

/// A run that ended well and did not finish all of its work, for the lists (Home, Runs). Keep `src/api/runSummaryTypes.ts` in sync.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PartialRun {
    pub run_id: String,
    pub partial: Vec<PartialFailure>,
}

/// Most runs a list asks about at once.
const PARTIAL_LIST_LIMIT: usize = 1000;

/// Which of `run_ids` succeeded with items that failed, and what failed. A run with no failed step in its events is left out
/// without its events being read; a run that does not exist is left out too.
///
/// # Errors
/// `AppError::Database` when storage fails.
pub fn list_partial_runs(db: &Database, run_ids: &[String]) -> AppResult<Vec<PartialRun>> {
    let mut found = Vec::new();
    for run_id in run_ids.iter().take(PARTIAL_LIST_LIMIT) {
        let Ok(run) = db.get_run(run_id) else { continue };
        if run.status != RunStatus::Succeeded || !db.run_has_failed_node(run_id)? {
            continue;
        }
        let events: Vec<Json> = db.list_run_events(run_id)?.into_iter().map(|record| record.event).collect();
        let partial = partial_failures(&events);
        if !partial.is_empty() {
            found.push(PartialRun { run_id: run_id.clone(), partial });
        }
    }
    Ok(found)
}

/// One agent's runs over the last 7 days, for its Home card. Keep `src/api/runSummaryTypes.ts` in sync.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AgentRunStats {
    pub agent_id: String,
    pub runs_this_week: u32,
    pub succeeded: u32,
    pub failed: u32,
    pub paused: u32,
    /// The agent's latest run ever, not only this week's.
    pub last_run_status: Option<RunStatus>,
    pub last_run_at: Option<String>,
    /// Counters summed over this week's runs (e.g. `messages_sent`).
    pub counters: Vec<RunCounter>,
}

/// Summary of a stored run.
///
/// # Errors
/// `AppError::NotFound` when the run does not exist; `AppError::Database` when storage fails.
///
/// # Example
/// ```no_run
/// # fn example(db: &graphrt_lib::storage::Database) -> graphrt_lib::error::AppResult<()> {
/// let summary = graphrt_lib::run_summary::get_run_summary(db, "run-id")?;
/// println!("{:?}", summary.headline);
/// # Ok(()) }
/// ```
pub fn get_run_summary(db: &Database, run_id: &str) -> AppResult<RunSummary> {
    let run = db.get_run(run_id)?;
    let events: Vec<Json> = db.list_run_events(run_id)?.into_iter().map(|record| record.event).collect();
    let mut summary = summarize_run(&run, &events);
    // The rest of the summary is still shown when the budget cannot be read (it says so).
    match crate::run_budget::run_budget(db, &run, &events) {
        Ok(budget) => summary.budget = Some(budget),
        Err(error) => {
            log::warn!("could not read the budget of run {run_id}: {error}");
            summary.budget_unavailable = true;
        }
    }
    Ok(summary)
}

/// Builds the summary of `run` from its events (graphrt `Event`s as JSON, in order).
pub fn summarize_run(run: &Run, events: &[Json]) -> RunSummary {
    let tally = EventTally::from_events(events);
    let outputs = run.outputs.as_ref().and_then(Json::as_object);
    let approvals = ApprovalCounts { waiting: count_waiting_approvals(run), ..tally.approvals };
    let visuals = collect_run_visuals(events, run.outputs.as_ref());
    RunSummary {
        run_id: run.id.clone(),
        agent_id: run.agent_id.clone(),
        status: run.status,
        started_at: run.started_at.clone(),
        finished_at: run.finished_at.clone(),
        duration_ms: run.finished_at.as_deref().and_then(|finished_at| duration_ms(&run.started_at, finished_at)),
        steps: tally.steps,
        partial: if run.status == RunStatus::Succeeded { partial_failures(events) } else { Vec::new() },
        approvals,
        usage: (tally.usage.total_tokens > 0 || tally.usage.prompt_tokens > 0).then_some(tally.usage),
        headline: outputs.and_then(read_headline),
        items: outputs.map(read_items).unwrap_or_default(),
        counters: outputs.map(read_counters).unwrap_or_default(),
        visuals: visuals.visuals,
        rejected_visuals: visuals.rejected,
        files: collect_run_files(run, events),
        error_message: run.error_message.clone(),
        closed_model: events
            .iter()
            .rev()
            .find(|event| event["type"] == "run_failed")
            .and_then(|event| event.get("closed_model"))
            .filter(|value| value.is_object())
            .cloned(),
        budget: None,
        budget_unavailable: false,
    }
}

/// Last-7-days stats for one agent, or for every agent when `agent_id` is `None`.
///
/// # Errors
/// `AppError::NotFound` when `agent_id` names no agent; `AppError::Database` when storage fails.
pub fn agent_run_stats(db: &Database, agent_id: Option<&str>) -> AppResult<Vec<AgentRunStats>> {
    agent_run_stats_at(db, agent_id, Utc::now())
}

/// [`agent_run_stats`] for a week ending at `now` (tests pass a fixed time).
fn agent_run_stats_at(db: &Database, agent_id: Option<&str>, now: DateTime<Utc>) -> AppResult<Vec<AgentRunStats>> {
    let agent_ids = match agent_id {
        Some(agent_id) => vec![db.get_agent(agent_id)?.id],
        None => db.list_agents()?.into_iter().map(|agent| agent.id).collect(),
    };
    let since = (now - chrono::Duration::days(STATS_WINDOW_DAYS)).to_rfc3339();
    let week_runs = db.list_runs_started_since(&since, agent_id)?;
    agent_ids
        .into_iter()
        .map(|agent_id| {
            let latest_filter = RunFilter { agent_id: Some(agent_id.clone()), status: None, limit: Some(1) };
            let latest_run = db.list_runs(&latest_filter)?.into_iter().next();
            let agent_week_runs: Vec<&Run> = week_runs.iter().filter(|run| run.agent_id == agent_id).collect();
            Ok(build_agent_stats(agent_id, &agent_week_runs, latest_run.as_ref()))
        })
        .collect()
}

fn build_agent_stats(agent_id: String, week_runs: &[&Run], latest_run: Option<&Run>) -> AgentRunStats {
    let count_status = |status: RunStatus| count_u32(week_runs.iter().filter(|run| run.status == status).count());
    let mut counters: Vec<RunCounter> = Vec::new();
    for outputs in week_runs.iter().filter_map(|run| run.outputs.as_ref().and_then(Json::as_object)) {
        for counter in read_counters(outputs) {
            add_counter(&mut counters, counter);
        }
    }
    AgentRunStats {
        agent_id,
        runs_this_week: count_u32(week_runs.len()),
        succeeded: count_status(RunStatus::Succeeded),
        failed: count_status(RunStatus::Failed),
        paused: count_status(RunStatus::Paused),
        last_run_status: latest_run.map(|run| run.status),
        last_run_at: latest_run.map(|run| run.started_at.clone()),
        counters,
    }
}

fn add_counter(counters: &mut Vec<RunCounter>, counter: RunCounter) {
    match counters.iter_mut().find(|existing| existing.name == counter.name) {
        Some(existing) => existing.value += counter.value,
        None => counters.push(counter),
    }
}

fn count_u32(count: usize) -> u32 {
    u32::try_from(count).unwrap_or(u32::MAX)
}

/// What the event log says about steps, approvals and token usage.
#[derive(Debug, Default)]
struct EventTally {
    steps: StepCounts,
    approvals: ApprovalCounts,
    usage: TokenUsage,
    /// Node kind by `exec_id`, then by `node_id` (for `node_skipped`, which has no exec id).
    kinds_by_exec_id: HashMap<String, String>,
    kinds_by_node_id: HashMap<String, String>,
}

impl EventTally {
    fn from_events(events: &[Json]) -> Self {
        let mut tally = Self::default();
        for event in events {
            tally.record(event);
        }
        tally
    }

    fn record(&mut self, event: &Json) {
        match event_text(event, "type") {
            Some("node_started") => self.record_kind(event),
            Some("node_succeeded") => self.record_success(event),
            Some("node_failed") if !self.is_bookkeeping(event) => self.steps.failed += 1,
            Some("node_skipped") if !self.is_bookkeeping(event) => self.steps.skipped += 1,
            _ => {}
        }
    }

    fn record_kind(&mut self, event: &Json) {
        let Some(kind) = event_text(event, "kind") else { return };
        if let Some(exec_id) = event_text(event, "exec_id") {
            self.kinds_by_exec_id.insert(exec_id.to_owned(), kind.to_owned());
        }
        if let Some(node_id) = event_text(event, "node_id") {
            self.kinds_by_node_id.insert(node_id.to_owned(), kind.to_owned());
        }
    }

    fn record_success(&mut self, event: &Json) {
        let kind = self.kind_of(event).map(str::to_owned);
        let kind = kind.as_deref();
        if kind.is_some_and(|kind| BOOKKEEPING_NODE_KINDS.contains(&kind)) {
            return;
        }
        self.steps.succeeded += 1;
        if kind == Some(HUMAN_INPUT_NODE_KIND) {
            self.record_approval(event);
        }
        if !kind.is_some_and(|kind| CONTAINER_NODE_KINDS.contains(&kind)) {
            self.record_usage(event);
        }
    }

    fn record_approval(&mut self, event: &Json) {
        let action = event.pointer("/outputs/action").and_then(Json::as_str).or_else(|| event_text(event, "branch"));
        match action {
            Some(action) if is_declining_action(action) => self.approvals.skipped += 1,
            Some(_) => self.approvals.approved += 1,
            None => {}
        }
    }

    fn record_usage(&mut self, event: &Json) {
        let Some(usage) = event.get("usage") else { return };
        let read = |field: &str| usage.get(field).and_then(Json::as_u64).unwrap_or(0);
        self.usage.prompt_tokens = self.usage.prompt_tokens.saturating_add(read("prompt_tokens"));
        self.usage.completion_tokens = self.usage.completion_tokens.saturating_add(read("completion_tokens"));
        self.usage.total_tokens = self.usage.total_tokens.saturating_add(read("total_tokens"));
    }

    fn kind_of(&self, event: &Json) -> Option<&str> {
        let by_exec_id = event_text(event, "exec_id").and_then(|exec_id| self.kinds_by_exec_id.get(exec_id));
        by_exec_id
            .or_else(|| event_text(event, "node_id").and_then(|node_id| self.kinds_by_node_id.get(node_id)))
            .map(String::as_str)
    }

    fn is_bookkeeping(&self, event: &Json) -> bool {
        self.kind_of(event).is_some_and(|kind| BOOKKEEPING_NODE_KINDS.contains(&kind))
    }
}

/// The steps of a run that did not do all of their work, from its events (graphrt `Event`s as JSON, in order): the iteration
/// steps that finished with `errors` (the items that failed, in the modes that go on after one), and the steps that send or
/// change something whose failure the document handled (`node_failed` with `handled: true`). Nothing else counts: a step that
/// failed and was not handled ends the run, and a handled failure of a step that only reads is the document's own fallback.
pub fn partial_failures(events: &[Json]) -> Vec<PartialFailure> {
    let mut found: Vec<PartialFailure> = Vec::new();
    let mut kinds: HashMap<String, (String, String)> = HashMap::new();
    let mut started: HashMap<String, u32> = HashMap::new();
    let mut handled: Vec<(String, String, String)> = Vec::new();
    for event in events {
        match event_text(event, "type") {
            Some("node_started") => {
                let (Some(exec_id), Some(node_id)) = (event_text(event, "exec_id"), event_text(event, "node_id"))
                else {
                    continue;
                };
                let kind = event_text(event, "kind").unwrap_or_default().to_owned();
                let title = event_text(event, "title").unwrap_or(node_id).to_owned();
                kinds.insert(exec_id.to_owned(), (kind, title));
                *started.entry(node_id.to_owned()).or_insert(0) += 1;
            }
            Some("node_succeeded") => {
                let Some(node_id) = event_text(event, "node_id") else { continue };
                let Some(errors) = event.pointer("/outputs/errors").and_then(Json::as_array).filter(|e| !e.is_empty())
                else {
                    continue;
                };
                let (kind, title) =
                    event_text(event, "exec_id").and_then(|exec_id| kinds.get(exec_id)).cloned().unwrap_or_default();
                if !CONTAINER_NODE_KINDS.contains(&kind.as_str()) {
                    continue;
                }
                let first =
                    errors.first().and_then(|error| error.get("error")).and_then(Json::as_str).unwrap_or_default();
                let items = items_of(events, node_id, event.pointer("/outputs/output").and_then(Json::as_array));
                found.push(PartialFailure {
                    step_id: node_id.to_owned(),
                    title: if title.is_empty() { node_id.to_owned() } else { title },
                    failed: count_u32(errors.len()),
                    total: items.max(count_u32(errors.len())),
                    first_error: short_error(first),
                    handled: false,
                    failed_steps: steps_failed_in(events, node_id),
                });
            }
            Some("node_failed") if event.get("handled").and_then(Json::as_bool) == Some(true) => {
                let (Some(node_id), Some(exec_id)) = (event_text(event, "node_id"), event_text(event, "exec_id"))
                else {
                    continue;
                };
                let (kind, title) = kinds.get(exec_id).cloned().unwrap_or_default();
                if crate::plugins::operations::sends(&kind) {
                    handled.push((
                        node_id.to_owned(),
                        title,
                        event_text(event, "error").unwrap_or_default().to_owned(),
                    ));
                }
            }
            _ => {}
        }
    }
    for (node_id, title, first_error) in &handled {
        if found.iter().any(|existing| existing.step_id == *node_id) {
            continue;
        }
        let failed = count_u32(handled.iter().filter(|(other, _, _)| other == node_id).count());
        found.push(PartialFailure {
            step_id: node_id.clone(),
            title: if title.is_empty() { node_id.clone() } else { title.clone() },
            failed,
            total: started.get(node_id).copied().unwrap_or(failed).max(failed),
            first_error: short_error(first_error),
            handled: true,
            failed_steps: vec![node_id.clone()],
        });
    }
    found
}

/// The ids of the steps that failed inside the body of the iteration `node_id` (an event whose frame is one of its items).
fn steps_failed_in(events: &[Json], node_id: &str) -> Vec<String> {
    let marker = format!("{node_id}[");
    let mut steps: Vec<String> = events
        .iter()
        .filter(|event| event_text(event, "type") == Some("node_failed"))
        .filter(|event| event_text(event, "frame").is_some_and(|frame| frame.contains(&marker)))
        .filter_map(|event| event_text(event, "node_id").map(str::to_owned))
        .collect();
    steps.sort();
    steps.dedup();
    steps
}

/// How many items the iteration `node_id` went through: the frames of its body that the events name (`each_product[3]`), else
/// the length of its output.
fn items_of(events: &[Json], node_id: &str, output: Option<&Vec<Json>>) -> u32 {
    let marker = format!("{node_id}[");
    let mut frames: Vec<&str> = events
        .iter()
        .filter_map(|event| event_text(event, "frame"))
        .filter_map(|frame| frame.find(&marker).and_then(|at| frame[at..].find(']').map(|end| &frame[..at + end + 1])))
        .collect();
    frames.sort_unstable();
    frames.dedup();
    count_u32(frames.len().max(output.map_or(0, Vec::len)))
}

fn short_error(error: &str) -> String {
    let one_line = error.split_whitespace().collect::<Vec<_>>().join(" ");
    if one_line.chars().count() <= PARTIAL_ERROR_CHARS {
        return one_line;
    }
    let cut: String = one_line.chars().take(PARTIAL_ERROR_CHARS).collect();
    format!("{}…", cut.trim_end())
}

fn event_text<'a>(event: &'a Json, field: &str) -> Option<&'a str> {
    event.get(field).and_then(Json::as_str)
}

fn is_declining_action(action: &str) -> bool {
    let action = action.trim().to_ascii_lowercase();
    DECLINING_ACTION_IDS.iter().any(|declining| action == *declining || action.starts_with(&format!("{declining}_")))
}

fn count_waiting_approvals(run: &Run) -> u32 {
    if run.status != RunStatus::Paused {
        return 0;
    }
    let reasons = run.pause_reasons.as_ref().and_then(Json::as_array);
    count_u32(reasons.map_or(0, |reasons| {
        reasons.iter().filter(|reason| event_text(reason, "kind") == Some(HUMAN_INPUT_PAUSE_KIND)).count()
    }))
}

fn duration_ms(started_at: &str, finished_at: &str) -> Option<i64> {
    let started = DateTime::parse_from_rfc3339(started_at).ok()?;
    let finished = DateTime::parse_from_rfc3339(finished_at).ok()?;
    Some((finished - started).num_milliseconds().max(0))
}

fn read_headline(outputs: &serde_json::Map<String, Json>) -> Option<String> {
    let summary = outputs.get("summary")?.as_str()?.trim();
    (!summary.is_empty()).then(|| summary.to_owned())
}

fn read_items(outputs: &serde_json::Map<String, Json>) -> Vec<Json> {
    let Some(items) = outputs.get("items").and_then(Json::as_array) else { return Vec::new() };
    items.iter().filter(|item| item.is_object()).cloned().collect()
}

fn read_counters(outputs: &serde_json::Map<String, Json>) -> Vec<RunCounter> {
    outputs
        .iter()
        .filter_map(|(name, value)| match value {
            Json::Number(number) => number.as_f64().map(|value| RunCounter { name: name.clone(), value }),
            _ => None,
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;
    use crate::error::AppError;
    use crate::storage::models::{Agent, AgentKind, NewAgent, RunTrigger};

    fn test_database() -> Database {
        Database::open_in_memory().unwrap()
    }

    fn create_agent(database: &Database, name: &str) -> Agent {
        database
            .create_agent(NewAgent {
                name: name.into(),
                kind: AgentKind::Task,
                description: "Send offers".into(),
                flow_yaml: "nodes: []".into(),
            })
            .unwrap()
    }

    fn set_run_times(database: &Database, run_id: &str, started_at: &str, finished_at: Option<&str>) {
        database
            .lock()
            .unwrap()
            .execute(
                "UPDATE runs SET started_at = ?1, finished_at = COALESCE(?2, finished_at) WHERE id = ?3",
                rusqlite::params![started_at, finished_at, run_id],
            )
            .unwrap();
    }

    fn started(node_id: &str, exec_id: &str, kind: &str) -> Json {
        json!({"type": "node_started", "frame": "", "node_id": node_id, "exec_id": exec_id, "kind": kind,
               "title": node_id, "attempt": 1})
    }

    fn succeeded(node_id: &str, exec_id: &str, extra: Json) -> Json {
        let mut event = json!({"type": "node_succeeded", "frame": "", "node_id": node_id, "exec_id": exec_id,
                               "outputs": {}, "elapsed_ms": 5});
        if let (Some(fields), Some(extra_fields)) = (event.as_object_mut(), extra.as_object()) {
            fields.extend(extra_fields.clone());
        }
        event
    }

    /// Events of the cafe flow with two cafes: one approved and sent, one skipped.
    fn cafe_run_events() -> Vec<Json> {
        let usage = json!({"prompt_tokens": 100, "completion_tokens": 20, "total_tokens": 120});
        vec![
            json!({"type": "run_started", "run_id": "r", "resumed": false}),
            started("start", "e0", "start"),
            succeeded("start", "e0", json!({})),
            started("find_cafes", "e1", "http-request"),
            succeeded("find_cafes", "e1", json!({})),
            started("each_cafe", "e2", "iteration"),
            started("each_cafe_start", "e3", "iteration-start"),
            succeeded("each_cafe_start", "e3", json!({})),
            started("draft_message", "e4", "llm"),
            succeeded("draft_message", "e4", json!({"usage": usage})),
            started("approve_message", "e5", "human-input"),
            json!({"type": "node_paused", "frame": "each_cafe[0]", "node_id": "approve_message", "exec_id": "e5",
                   "reason": {"kind": "human_input"}}),
            json!({"type": "run_paused", "reasons": []}),
            json!({"type": "run_started", "run_id": "r", "resumed": true}),
            started("approve_message", "e5", "human-input"),
            succeeded("approve_message", "e5", json!({"outputs": {"action": "send", "note": null}, "branch": "send"})),
            started("send_message", "e6", "http-request"),
            succeeded("send_message", "e6", json!({})),
            started("draft_message", "e7", "llm"),
            succeeded("draft_message", "e7", json!({"usage": usage})),
            started("approve_message", "e8", "human-input"),
            succeeded("approve_message", "e8", json!({"outputs": {"action": "skip"}, "branch": "skip"})),
            json!({"type": "node_skipped", "frame": "each_cafe[1]", "node_id": "send_message"}),
            // The iteration repeats its body's usage; it must not be counted twice.
            succeeded(
                "each_cafe",
                "e2",
                json!({"usage": {"prompt_tokens": 200, "completion_tokens": 40, "total_tokens": 240}}),
            ),
            started("end", "e9", "end"),
            succeeded("end", "e9", json!({})),
            json!({"type": "run_succeeded", "outputs": {}, "usage": usage, "handled_errors": 0, "elapsed_ms": 9}),
        ]
    }

    #[test]
    fn summary_reads_steps_approvals_usage_and_outputs_from_scripted_events() {
        let database = test_database();
        let agent = create_agent(&database, "Cafe offers");
        let run = database.insert_run(&agent.id, 1, RunTrigger::Manual).unwrap();
        for event in cafe_run_events() {
            database.append_run_event(&run.id, &event).unwrap();
        }
        let outputs = json!({
            "summary": "Sent the offer to 1 of 2 cafes in Rajabasa.",
            "items": [{"name": "Kopi Kita", "status": "sent"}, {"name": "Teh Tarik", "status": "skipped"}, "not an object"],
            "places_found": 2,
            "messages_sent": 1,
            "ready": true,
        });
        database.finish_run(&run.id, RunStatus::Succeeded, Some(&outputs), None).unwrap();
        set_run_times(&database, &run.id, "2026-11-18T09:00:00+00:00", Some("2026-11-18T09:01:30.500+00:00"));

        let summary = get_run_summary(&database, &run.id).unwrap();

        assert_eq!(summary.status, RunStatus::Succeeded);
        assert_eq!(summary.duration_ms, Some(90_500));
        // find_cafes, each_cafe, 2 drafts, 2 approvals, 1 send; send skipped once; bookkeeping ignored.
        assert_eq!(summary.steps, StepCounts { succeeded: 7, failed: 0, skipped: 1 });
        assert_eq!(summary.approvals, ApprovalCounts { approved: 1, skipped: 1, waiting: 0 });
        assert_eq!(summary.usage, Some(TokenUsage { prompt_tokens: 200, completion_tokens: 40, total_tokens: 240 }));
        assert_eq!(summary.headline.as_deref(), Some("Sent the offer to 1 of 2 cafes in Rajabasa."));
        assert_eq!(summary.items.len(), 2);
        assert_eq!(summary.items[1]["status"], "skipped");
        let counter_names: Vec<&str> = summary.counters.iter().map(|counter| counter.name.as_str()).collect();
        assert_eq!(counter_names.len(), 2);
        assert!(counter_names.contains(&"places_found") && counter_names.contains(&"messages_sent"));
        assert!(summary.error_message.is_none());
    }

    #[test]
    fn paused_run_counts_waiting_approvals_and_has_no_duration() {
        let database = test_database();
        let agent = create_agent(&database, "Cafe offers");
        let run = database.insert_run(&agent.id, 1, RunTrigger::Manual).unwrap();
        let reasons = json!([{"frame": "", "node_id": "approve_message", "kind": "human_input", "data": {}}]);
        database.mark_run_paused(&run.id, "{}", &reasons).unwrap();

        let summary = get_run_summary(&database, &run.id).unwrap();

        assert_eq!(summary.approvals.waiting, 1);
        assert!(summary.duration_ms.is_none());
    }

    #[test]
    fn empty_run_has_zero_counts_and_no_outputs() {
        let database = test_database();
        let agent = create_agent(&database, "Quiet");
        let run = database.insert_run(&agent.id, 1, RunTrigger::Test).unwrap();
        database.finish_run(&run.id, RunStatus::Failed, None, Some("model timed out")).unwrap();

        let summary = get_run_summary(&database, &run.id).unwrap();

        assert_eq!(summary.steps, StepCounts::default());
        assert_eq!(summary.approvals, ApprovalCounts::default());
        assert!(summary.usage.is_none());
        assert!(summary.headline.is_none());
        assert!(summary.items.is_empty());
        assert!(summary.counters.is_empty());
        assert_eq!(summary.error_message.as_deref(), Some("model timed out"));
        assert!(summary.duration_ms.is_some());
    }

    #[test]
    fn blank_summary_and_non_list_items_are_ignored() {
        let database = test_database();
        let agent = create_agent(&database, "Odd outputs");
        let run = database.insert_run(&agent.id, 1, RunTrigger::Manual).unwrap();
        let outputs = json!({"summary": "   ", "items": {"name": "not a list"}, "count": "3"});
        database.finish_run(&run.id, RunStatus::Succeeded, Some(&outputs), None).unwrap();

        let summary = get_run_summary(&database, &run.id).unwrap();

        assert!(summary.headline.is_none());
        assert!(summary.items.is_empty());
        assert!(summary.counters.is_empty());
    }

    #[test]
    fn failed_steps_count_and_declining_actions_are_recognised() {
        let events = vec![
            started("call", "e1", "http-request"),
            json!({"type": "node_failed", "frame": "", "node_id": "call", "exec_id": "e1", "error": "boom",
                   "error_type": "http", "handled": true, "elapsed_ms": 1}),
            started("ask", "e2", "human-input"),
            succeeded("ask", "e2", json!({"outputs": {"action": "reject_all"}})),
            started("ask_again", "e3", "human-input"),
            succeeded("ask_again", "e3", json!({"branch": "approve"})),
        ];
        let run = Run {
            id: "r".into(),
            agent_id: "a".into(),
            agent_version: 1,
            trigger: RunTrigger::Manual,
            status: RunStatus::Running,
            started_at: "2026-11-18T09:00:00+00:00".into(),
            finished_at: None,
            outputs: None,
            error_message: None,
            error_type: None,
            pause_reasons: None,
        };

        let summary = summarize_run(&run, &events);

        assert_eq!(summary.steps, StepCounts { succeeded: 2, failed: 1, skipped: 0 });
        assert_eq!(summary.approvals, ApprovalCounts { approved: 1, skipped: 1, waiting: 0 });
    }

    #[test]
    fn missing_run_is_not_found() {
        assert!(matches!(get_run_summary(&test_database(), "ghost"), Err(AppError::NotFound(_))));
    }

    #[test]
    fn stats_cover_the_last_seven_days_and_sum_counters() {
        let database = test_database();
        let agent = create_agent(&database, "Cafe offers");
        let idle_agent = create_agent(&database, "Idle");
        let now: DateTime<Utc> = "2026-11-18T12:00:00Z".parse().unwrap();

        let old_run = database.insert_run(&agent.id, 1, RunTrigger::Schedule).unwrap();
        database.finish_run(&old_run.id, RunStatus::Succeeded, Some(&json!({"messages_sent": 40})), None).unwrap();
        set_run_times(&database, &old_run.id, "2026-11-10T09:00:00+00:00", None);

        let monday = database.insert_run(&agent.id, 1, RunTrigger::Schedule).unwrap();
        database
            .finish_run(&monday.id, RunStatus::Succeeded, Some(&json!({"messages_sent": 5, "summary": "x"})), None)
            .unwrap();
        set_run_times(&database, &monday.id, "2026-11-16T09:00:00+00:00", None);

        let tuesday = database.insert_run(&agent.id, 1, RunTrigger::Schedule).unwrap();
        database.finish_run(&tuesday.id, RunStatus::Failed, None, Some("offline")).unwrap();
        set_run_times(&database, &tuesday.id, "2026-11-17T09:00:00+00:00", None);

        let today = database.insert_run(&agent.id, 1, RunTrigger::Manual).unwrap();
        database
            .finish_run(&today.id, RunStatus::Succeeded, Some(&json!({"messages_sent": 2, "places_found": 9})), None)
            .unwrap();
        set_run_times(&database, &today.id, "2026-11-18T09:00:00+00:00", None);

        let waiting = database.insert_run(&agent.id, 1, RunTrigger::Schedule).unwrap();
        database.mark_run_paused(&waiting.id, "{}", &json!([])).unwrap();
        set_run_times(&database, &waiting.id, "2026-11-18T10:00:00+00:00", None);

        let stats = agent_run_stats_at(&database, None, now).unwrap();
        assert_eq!(stats.len(), 2);
        let cafe = stats.iter().find(|stats| stats.agent_id == agent.id).unwrap();
        assert_eq!(cafe.runs_this_week, 4);
        assert_eq!((cafe.succeeded, cafe.failed, cafe.paused), (2, 1, 1));
        assert_eq!(cafe.last_run_status, Some(RunStatus::Paused));
        assert_eq!(cafe.last_run_at.as_deref(), Some("2026-11-18T10:00:00+00:00"));
        assert_eq!(
            cafe.counters,
            [
                RunCounter { name: "messages_sent".into(), value: 7.0 },
                RunCounter { name: "places_found".into(), value: 9.0 },
            ]
        );

        let idle = stats.iter().find(|stats| stats.agent_id == idle_agent.id).unwrap();
        assert_eq!(idle.runs_this_week, 0);
        assert!(idle.last_run_status.is_none() && idle.last_run_at.is_none() && idle.counters.is_empty());
    }

    #[test]
    fn stats_keep_an_older_last_run_and_filter_by_agent() {
        let database = test_database();
        let agent = create_agent(&database, "Monthly");
        create_agent(&database, "Other");
        let now: DateTime<Utc> = "2026-11-18T12:00:00Z".parse().unwrap();
        let old_run = database.insert_run(&agent.id, 1, RunTrigger::Schedule).unwrap();
        database.finish_run(&old_run.id, RunStatus::Succeeded, None, None).unwrap();
        set_run_times(&database, &old_run.id, "2026-10-01T09:00:00+00:00", None);

        let stats = agent_run_stats_at(&database, Some(&agent.id), now).unwrap();

        assert_eq!(stats.len(), 1);
        assert_eq!(stats[0].runs_this_week, 0);
        assert_eq!(stats[0].last_run_status, Some(RunStatus::Succeeded));
        assert!(matches!(agent_run_stats(&database, Some("ghost")), Err(AppError::NotFound(_))));
    }
}

/// The events of the runs item 378's rounds recorded (`fixtures/run-events/`), to check what a run did not finish.
#[cfg(test)]
mod partial_tests {
    use super::*;

    fn events(text: &str) -> Vec<Json> {
        text.lines().filter_map(|line| serde_json::from_str(line).ok()).collect()
    }

    const ALL_FAILED: &str = include_str!("../fixtures/run-events/item378-rerun7-uc07-all-items-failed.jsonl");
    const TWO_OF_FIVE: &str = include_str!("../fixtures/run-events/item378-rerun10-uc07-two-of-five.jsonl");
    const SEND_HANDLED: &str = include_str!("../fixtures/run-events/item378-rerun9-uc05-send-handled.jsonl");
    const CLEAN: [&str; 4] = [
        include_str!("../fixtures/run-events/item378-rerun10-uc08-clean.jsonl"),
        include_str!("../fixtures/run-events/item378-rerun9-uc06-clean.jsonl"),
        include_str!("../fixtures/run-events/item378-rerun8-uc06-clean.jsonl"),
        include_str!("../fixtures/run-events/item378-rerun9-uc09-clean.jsonl"),
    ];

    #[test]
    fn a_run_whose_five_items_all_failed_is_partial_five_of_five() {
        let found = partial_failures(&events(ALL_FAILED));
        assert_eq!(found.len(), 1, "{found:?}");
        assert_eq!((found[0].step_id.as_str(), found[0].failed, found[0].total), ("each_product", 5, 5));
        assert!(found[0].first_error.contains("dns error"), "{}", found[0].first_error);
        assert!(!found[0].handled);
    }

    #[test]
    fn a_run_with_two_items_without_a_price_is_partial_two_of_five() {
        let found = partial_failures(&events(TWO_OF_FIVE));
        assert_eq!(found.len(), 1, "{found:?}");
        assert_eq!((found[0].step_id.as_str(), found[0].failed, found[0].total), ("each_product", 2, 5));
        assert_eq!(found[0].first_error, "missing output `our_price`");
    }

    #[test]
    fn a_send_step_whose_failure_the_document_handled_is_partial_one_handled() {
        let found = partial_failures(&events(SEND_HANDLED));
        assert_eq!(found.len(), 1, "{found:?}");
        assert_eq!((found[0].step_id.as_str(), found[0].failed, found[0].total), ("send_email_report", 1, 1));
        assert!(found[0].handled && found[0].first_error.starts_with("No email password"), "{:?}", found[0]);
    }

    #[test]
    fn runs_that_did_all_of_their_work_are_not_partial() {
        for (number, clean) in CLEAN.iter().enumerate() {
            assert_eq!(partial_failures(&events(clean)), [], "clean run {number}");
        }
    }

    #[test]
    fn the_summary_of_a_succeeded_run_carries_it_and_a_failed_run_does_not() {
        use crate::storage::models::{Run, RunTrigger};
        let run = |status: RunStatus| Run {
            id: "r".into(),
            agent_id: "a".into(),
            agent_version: 1,
            trigger: RunTrigger::Manual,
            status,
            started_at: "2026-12-01T00:00:00Z".into(),
            finished_at: Some("2026-12-01T00:00:15Z".into()),
            outputs: None,
            error_message: None,
            error_type: None,
            pause_reasons: None,
        };
        let all = events(ALL_FAILED);
        assert_eq!(summarize_run(&run(RunStatus::Succeeded), &all).partial.len(), 1);
        assert_eq!(summarize_run(&run(RunStatus::Failed), &all).partial, []);
    }

    #[test]
    fn an_error_is_cut_to_one_short_line() {
        let long = format!("first line\n{}", "x".repeat(400));
        let cut = short_error(&long);
        assert!(!cut.contains('\n') && cut.chars().count() <= PARTIAL_ERROR_CHARS + 1, "{cut}");
        assert_eq!(short_error("  a   b "), "a b");
    }

    /// Item 378's reruns 4 to 10, recorded runs (`<round>/raw/<uc>/graphrt-auto/<uc>-a1/events.jsonl`): how many runs that
    /// succeeded say they did not finish all of their work. `GRAPHRT_RCA_ROUNDS=~/.cache/graphrt-rounds cargo test --lib
    /// run_summary::partial_tests::rca_partial_replay -- --ignored --nocapture`
    #[test]
    #[ignore = "needs the recorded rounds of item 378 (reruns 4 to 10); no model, no network"]
    fn rca_partial_replay() {
        let rounds = match std::env::var("GRAPHRT_RCA_ROUNDS") {
            Ok(path) => std::path::PathBuf::from(path),
            Err(_) => std::path::PathBuf::from(std::env::var("HOME").unwrap_or_default()).join(".cache/graphrt-rounds"),
        };
        let (mut runs, mut succeeded, mut flagged) = (0, 0, 0);
        for round in 4..=10 {
            let raw = rounds.join(format!("round-item378-rerun{round}")).join("raw");
            let Ok(entries) = std::fs::read_dir(&raw) else { continue };
            let mut cases: Vec<String> =
                entries.filter_map(Result::ok).map(|entry| entry.file_name().to_string_lossy().into_owned()).collect();
            cases.sort();
            for case in cases {
                let path = raw.join(&case).join("graphrt-auto").join(format!("{case}-a1")).join("events.jsonl");
                let Ok(text) = std::fs::read_to_string(&path) else { continue };
                runs += 1;
                let all = events(&text);
                if all.last().and_then(|event| event_text(event, "type")) != Some("run_succeeded") {
                    continue;
                }
                succeeded += 1;
                let found = partial_failures(&all);
                if !found.is_empty() {
                    flagged += 1;
                    let said: Vec<String> = found
                        .iter()
                        .map(|failure| {
                            format!(
                                "{} {}/{} handled={}",
                                failure.step_id, failure.failed, failure.total, failure.handled
                            )
                        })
                        .collect();
                    println!("PARTIAL rerun{round} {case}: {}", said.join(", "));
                }
            }
        }
        println!("PARTIAL runs {runs}: succeeded {succeeded}, said to be in part {flagged}");
    }
}
