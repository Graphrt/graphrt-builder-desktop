//! Two recordings side by side (`graphrt recording diff`), as the facts a person can read: for
//! each step, whether it called the same models and tools and got the same answers.

use graphrt_record::inspect::{self, CallChange, NodeComparison, NodeOverview};
use serde::Serialize;

use super::RecordingStore;
use crate::error::AppResult;

/// What the answer of one step looked like in each run, when it differs.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct StepChange {
    /// Which call of the step, from 1.
    pub call: usize,
    /// `model`, `tool`, `node`...
    pub kind: String,
    /// What was sent differently, one line each.
    pub sent: Vec<String>,
    /// What came back, first run then second run.
    pub answer: Option<(String, String)>,
}

/// One step in both runs.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct StepComparison {
    /// The step's id; `None` for calls that belong to no step.
    pub step: Option<String>,
    pub same: bool,
    /// The step made no call in the first / the second run.
    pub only_in_second: bool,
    pub only_in_first: bool,
    pub models_first: Vec<String>,
    pub models_second: Vec<String>,
    pub tokens_first: u64,
    pub tokens_second: u64,
    pub changes: Vec<StepChange>,
}

/// The two recordings compared.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct RecordingComparison {
    pub first_run_id: String,
    pub second_run_id: String,
    /// No step differs in what it called, which model, what it sent or what came back.
    pub identical: bool,
    pub steps: Vec<StepComparison>,
}

fn tokens(side: Option<&NodeOverview>) -> u64 {
    side.map_or(0, |node| node.prompt_tokens.saturating_add(node.completion_tokens))
}

fn change(change: &CallChange) -> StepChange {
    StepChange {
        call: change.call,
        kind: change.kind.clone(),
        sent: change.input.clone(),
        answer: change.answer.clone(),
    }
}

fn step(node: &NodeComparison) -> StepComparison {
    StepComparison {
        step: node.node.clone(),
        same: node.same,
        only_in_first: node.b.is_none(),
        only_in_second: node.a.is_none(),
        models_first: node.a.as_ref().map(|side| side.models.clone()).unwrap_or_default(),
        models_second: node.b.as_ref().map(|side| side.models.clone()).unwrap_or_default(),
        tokens_first: tokens(node.a.as_ref()),
        tokens_second: tokens(node.b.as_ref()),
        changes: node.changes.iter().map(change).collect(),
    }
}

/// Compares the recordings of two runs.
///
/// # Errors
/// `NotFound` when a run has no recording.
pub fn compare_runs(store: &RecordingStore, first: &str, second: &str) -> AppResult<RecordingComparison> {
    let (a, b) = (store.load(first)?, store.load(second)?);
    let comparison = inspect::compare(&a, &b);
    Ok(RecordingComparison {
        first_run_id: first.to_owned(),
        second_run_id: second.to_owned(),
        identical: comparison.identical,
        steps: comparison.nodes.iter().map(step).collect(),
    })
}
