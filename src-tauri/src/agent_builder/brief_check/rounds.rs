//! The rounds of the check: check the agent, and while a required item fails ask the builder for one change, within
//! the limits. The loop knows nothing about models, runs or money: `check` gives the verdicts of the agent as it is now,
//! `gate` says whether another round may be paid (and asks the person when it must), `fix` asks the builder. That keeps
//! the stopping rules in one place and testable without a model:
//!
//! - stops when no required item fails;
//! - stops after `max_repairs` changes, or when `gate` says so (the build's limit, or the person said no);
//! - stops when a change leaves the same required items failing (no progress: the same problem again);
//! - goes back to the version before a change that made a required item fail that passed before, without fixing as
//!   many (worse);
//! - stops when the builder changed nothing.

use std::collections::BTreeSet;
use std::future::Future;

use super::checklist::Item;
use super::program::Verdict;

/// What a check of the agent gave.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub(crate) struct Checked {
    pub verdicts: Vec<Verdict>,
    /// Why the agent could not be checked at all (a plugin or a key is missing).
    pub not_checked: Option<String>,
}

/// Why the rounds stopped.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Stop {
    /// Every required item passed.
    Passed,
    NotChecked(String),
    /// The same required items failed again after a change.
    NoProgress,
    /// A change made it worse; the version before it was kept.
    Worse,
    OutOfRepairs,
    /// Another round would pass the build's limit.
    OutOfBudget,
    /// The person did not agree to spend more.
    Declined,
    /// The builder changed nothing.
    NoChange,
}

/// What a fix gave back.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Fixed {
    pub summary: String,
    pub previous_version: i64,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Outcome {
    pub stop: Stop,
    /// The verdicts of the version that was kept.
    pub verdicts: Vec<Verdict>,
    pub fixes: Vec<String>,
    /// The version to go back to, when the last change made it worse.
    pub restore: Option<i64>,
    /// How many times the agent was checked.
    pub checks: usize,
}

/// Ids of the required items that failed.
pub(crate) fn failing_required(items: &[Item], verdicts: &[Verdict]) -> BTreeSet<String> {
    verdicts
        .iter()
        .filter(|verdict| !verdict.pass && items.iter().any(|item| item.id == verdict.id && item.required))
        .map(|verdict| verdict.id.clone())
        .collect()
}

/// The request to the builder: `header`, then each failed item (the required first) with what is missing.
pub(crate) fn fix_request(header: &str, items: &[Item], verdicts: &[Verdict]) -> String {
    let mut lines = Vec::new();
    for required in [true, false] {
        for item in items.iter().filter(|item| item.required == required) {
            if let Some(verdict) = verdicts.iter().find(|verdict| verdict.id == item.id && !verdict.pass) {
                let reason = if verdict.reason.trim().is_empty() {
                    String::new()
                } else {
                    format!(" ({})", verdict.reason.trim())
                };
                lines.push(format!("- {}{reason}", item.text));
            }
        }
    }
    format!("{}\n{}", header.trim_end(), lines.join("\n"))
}

/// Runs the rounds.
pub(crate) async fn run<Check, CheckFuture, Gate, GateFuture, Fix, FixFuture>(
    items: &[Item],
    max_repairs: usize,
    fix_header: &str,
    mut check: Check,
    mut gate: Gate,
    mut fix: Fix,
) -> Outcome
where
    Check: FnMut() -> CheckFuture,
    CheckFuture: Future<Output = Checked>,
    Gate: FnMut() -> GateFuture,
    GateFuture: Future<Output = Option<Stop>>,
    Fix: FnMut(String) -> FixFuture,
    FixFuture: Future<Output = Option<Fixed>>,
{
    let mut outcome = Outcome { stop: Stop::Passed, verdicts: Vec::new(), fixes: Vec::new(), restore: None, checks: 0 };
    let mut before_fix: Option<(BTreeSet<String>, i64)> = None;
    loop {
        let checked = check().await;
        outcome.checks += 1;
        if let Some(reason) = checked.not_checked {
            // A change after which the agent no longer runs is worse than the version before it.
            match before_fix {
                Some((_, version)) => {
                    outcome.stop = Stop::Worse;
                    outcome.restore = Some(version);
                }
                None => outcome.stop = Stop::NotChecked(reason),
            }
            return outcome;
        }
        let failing = failing_required(items, &checked.verdicts);
        if let Some((failing_before, version)) = &before_fix {
            let new_failures = failing.difference(failing_before).count();
            if new_failures > 0 && failing.len() >= failing_before.len() {
                outcome.stop = Stop::Worse;
                outcome.restore = Some(*version);
                return outcome;
            }
            if !failing.is_empty() && failing == *failing_before {
                outcome.verdicts = checked.verdicts;
                outcome.stop = Stop::NoProgress;
                return outcome;
            }
        }
        outcome.verdicts = checked.verdicts;
        if failing.is_empty() {
            outcome.stop = Stop::Passed;
            return outcome;
        }
        if outcome.fixes.len() >= max_repairs {
            outcome.stop = Stop::OutOfRepairs;
            return outcome;
        }
        if let Some(stop) = gate().await {
            outcome.stop = stop;
            return outcome;
        }
        let Some(fixed) = fix(fix_request(fix_header, items, &outcome.verdicts)).await else {
            outcome.stop = Stop::NoChange;
            return outcome;
        };
        before_fix = Some((failing, fixed.previous_version));
        outcome.fixes.push(fixed.summary);
    }
}
