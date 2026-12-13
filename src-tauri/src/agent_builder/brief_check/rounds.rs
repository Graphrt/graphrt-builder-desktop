//! The rounds of the check: check the agent, and while a required item fails ask the builder for one change, within
//! the limits. The loop knows nothing about models, runs or money: `check` gives the verdicts of the agent as it is now,
//! `gate` says whether another round may be paid (and asks the person when it must), `fix` asks the builder. That keeps
//! the stopping rules in one place and testable without a model:
//!
//! - stops when no required item fails (an item that waits for the person's answer is not a failure here);
//! - stops after `max_repairs` changes, or when `gate` says so (the build's limit, or the person said no);
//! - stops when a change leaves the same required items failing (no progress: the same problem again);
//! - a change that makes a required item fail that passed before, without fixing as many, is undone (worse);
//! - stops when the builder changed nothing, or asked the person a question (its question is in the chat);
//! - whatever stops the rounds, the best version checked is the one kept (fewest required items failing, then fewest
//!   items failing), so a limit that ends the rounds after a worse change never leaves that change in place.

use std::collections::BTreeSet;
use std::future::Future;

use super::checklist::Item;
use super::program::Verdict;
use super::waiting::Waiting;

/// What a check of the agent gave.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub(crate) struct Checked {
    pub verdicts: Vec<Verdict>,
    /// Why the agent could not be checked at all (a plugin or a key is missing).
    pub not_checked: Option<String>,
    /// The version of the agent that was checked.
    pub version: i64,
    /// The items that wait for the person's answer to the app's question ([`super::waiting`]): not in `verdicts`,
    /// never sent to the builder.
    pub waiting: Vec<Waiting>,
    /// Failures already sent to the builder by an earlier check and not fixed since ([`super::sent`]): after a chat
    /// change they are not sent again, and the rounds do not count them.
    pub known: Vec<Verdict>,
}

/// Why the rounds stopped.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Stop {
    /// Every required item passed.
    Passed,
    NotChecked(String),
    /// The same required items failed again after a change.
    NoProgress,
    /// A change made it worse; it was undone.
    Worse,
    OutOfRepairs,
    /// Another round would pass the build's limit.
    OutOfBudget,
    /// The person did not agree to spend more.
    Declined,
    /// The builder changed nothing.
    NoChange,
    /// The builder needs the person's answer (its question is in the chat).
    NeedsAnswer,
}

/// What a fix gave back.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Fixed {
    pub summary: String,
    pub previous_version: i64,
}

/// What asking the builder for a fix ended with.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum FixOutcome {
    Changed(Fixed),
    NoChange,
    /// It asked the person instead of changing the agent.
    Asked,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Outcome {
    pub stop: Stop,
    /// The verdicts of the version that was kept.
    pub verdicts: Vec<Verdict>,
    /// What waits for the person's answer in the version that was kept.
    pub waiting: Vec<Waiting>,
    /// The failures sent before and not sent again, in the version that was kept.
    pub known: Vec<Verdict>,
    pub fixes: Vec<String>,
    /// The version to go back to: the best one checked, when the last one checked is not it.
    pub restore: Option<i64>,
    /// How many times the agent was checked.
    pub checks: usize,
}

/// How good a check was: fewer required items failing first, then fewer items failing.
fn score(items: &[Item], verdicts: &[Verdict]) -> (usize, usize) {
    (failing_required(items, verdicts).len(), verdicts.iter().filter(|verdict| !verdict.pass).count())
}

/// Ids of the required items that failed.
pub(crate) fn failing_required(items: &[Item], verdicts: &[Verdict]) -> BTreeSet<String> {
    verdicts
        .iter()
        .filter(|verdict| !verdict.pass && items.iter().any(|item| item.id == verdict.id && item.required))
        .map(|verdict| verdict.id.clone())
        .collect()
}

/// What the run of the kept version stopped with, when a run item of the checklist failed: the reason of its verdict (the
/// step and its error). `None` when every run item passed, or none was judged. An item of the request that is not met
/// is not a run error.
pub(crate) fn run_error<'a>(items: &[Item], verdicts: &'a [Verdict]) -> Option<&'a str> {
    verdicts
        .iter()
        .find(|verdict| {
            !verdict.pass
                && items.iter().any(|item| item.id == verdict.id && item.check == super::checklist::Check::RunOk)
        })
        .map(|verdict| verdict.reason.as_str())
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

/// The best version checked: its score, its version, its verdicts and what waits in it.
type Best = ((usize, usize), i64, Vec<Verdict>, Vec<Waiting>, Vec<Verdict>);

/// Runs the rounds. `fix` is given the verdicts of the version to fix.
pub(crate) async fn run<Check, CheckFuture, Gate, GateFuture, Fix, FixFuture>(
    items: &[Item],
    max_repairs: usize,
    mut check: Check,
    mut gate: Gate,
    mut fix: Fix,
) -> Outcome
where
    Check: FnMut() -> CheckFuture,
    CheckFuture: Future<Output = Checked>,
    Gate: FnMut() -> GateFuture,
    GateFuture: Future<Output = Option<Stop>>,
    Fix: FnMut(Vec<Verdict>) -> FixFuture,
    FixFuture: Future<Output = FixOutcome>,
{
    let mut outcome = Outcome {
        stop: Stop::Passed,
        verdicts: Vec::new(),
        waiting: Vec::new(),
        known: Vec::new(),
        fixes: Vec::new(),
        restore: None,
        checks: 0,
    };
    // The best version checked: its score, its version, its verdicts and what waits in it.
    let mut best: Option<Best> = None;
    let mut failing_before: Option<BTreeSet<String>> = None;
    let stop_at_best = |mut outcome: Outcome, stop: Stop, best: &Option<Best>, last: i64| {
        outcome.stop = stop;
        if let Some((_, version, verdicts, waiting, known)) = best {
            if *version != last {
                outcome.restore = Some(*version);
                outcome.verdicts = verdicts.clone();
                outcome.waiting = waiting.clone();
                outcome.known = known.clone();
            }
        }
        outcome
    };
    loop {
        let checked = check().await;
        outcome.checks += 1;
        if let Some(reason) = checked.not_checked {
            // A change after which the agent no longer runs is worse than the version before it.
            return match failing_before {
                Some(_) => stop_at_best(outcome, Stop::Worse, &best, checked.version),
                None => {
                    outcome.stop = Stop::NotChecked(reason);
                    outcome
                }
            };
        }
        let failing = failing_required(items, &checked.verdicts);
        let checked_score = score(items, &checked.verdicts);
        if let Some(before) = &failing_before {
            let new_failures = failing.difference(before).count();
            if new_failures > 0 && failing.len() >= before.len() {
                return stop_at_best(outcome, Stop::Worse, &best, checked.version);
            }
        }
        if best.as_ref().is_none_or(|(best_score, _, _, _, _)| checked_score <= *best_score) {
            best = Some((
                checked_score,
                checked.version,
                checked.verdicts.clone(),
                checked.waiting.clone(),
                checked.known.clone(),
            ));
        }
        outcome.verdicts = checked.verdicts;
        outcome.waiting = checked.waiting;
        outcome.known = checked.known;
        if failing.is_empty() {
            outcome.stop = Stop::Passed;
            return outcome;
        }
        if failing_before.as_ref() == Some(&failing) {
            return stop_at_best(outcome, Stop::NoProgress, &best, checked.version);
        }
        if outcome.fixes.len() >= max_repairs {
            return stop_at_best(outcome, Stop::OutOfRepairs, &best, checked.version);
        }
        if let Some(stop) = gate().await {
            return stop_at_best(outcome, stop, &best, checked.version);
        }
        match fix(outcome.verdicts.clone()).await {
            FixOutcome::Changed(fixed) => {
                failing_before = Some(failing);
                outcome.fixes.push(fixed.summary);
            }
            FixOutcome::NoChange => return stop_at_best(outcome, Stop::NoChange, &best, checked.version),
            FixOutcome::Asked => return stop_at_best(outcome, Stop::NeedsAnswer, &best, checked.version),
        }
    }
}
