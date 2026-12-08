//! The loop that makes an agent match the person's example: run it on the example input, compare
//! the result with the example result, and while it does not match ask the builder to close the
//! gaps, up to [`Limits`].
//!
//! The loop knows nothing about models or files: `run` gives what the agent made, `fix` asks the
//! builder to change the agent. That keeps the stopping rules in one place and testable without a
//! model:
//!
//! - stops when the result matches;
//! - stops after `max_fixes` fixes, or when the model calls it spent (runs and fixes) reach
//!   `max_model_calls`, whichever comes first;
//! - stops when a fix changed nothing, or made the result worse (the best version is kept);
//! - never counts a copied figure as a match: a workflow that writes out the example's answer is a
//!   gap of its own.

use std::future::Future;

use super::facts::Facts;
use super::score::{compare, copied_figures, Report};
use crate::agent_builder::language::Language;

/// Bounds of the loop. Both are about money: a round is one run of the agent and one builder call.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Limits {
    /// Most times the builder is asked to fix the agent.
    pub max_fixes: u8,
    /// Most model calls, the agent's own and the builder's, in all.
    pub max_model_calls: u32,
}

impl Default for Limits {
    fn default() -> Self {
        Self { max_fixes: 3, max_model_calls: 60 }
    }
}

/// What one run of the agent on the example input gave.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct RunResult {
    /// What the agent made: the values its end step gave and the files it wrote.
    pub produced: Vec<Facts>,
    /// Model calls the agent's own steps made (0 when the run was served from a recording).
    pub model_calls: u32,
    /// The agent's document that ran, to see whether it holds the example's figures.
    pub flow_yaml: String,
    /// Why the agent could not run, when it did not.
    pub not_run: Option<String>,
}

/// Why the loop stopped.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Stop {
    /// The result matches the example.
    Matched,
    /// The agent could not run on the example (a key or a plugin is missing).
    NotRun(String),
    /// The fixes allowed were used.
    OutOfFixes,
    /// The model calls allowed were used.
    OutOfBudget,
    /// The builder changed nothing.
    NoChange,
    /// The last fix made the result worse; the earlier version was kept.
    Worse,
}

/// What a round did, for the line the person reads.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Round {
    pub percent: u32,
    pub gaps: usize,
}

/// The end of the loop.
#[derive(Debug, Clone, PartialEq)]
pub struct Outcome {
    /// The report of the version that was kept.
    pub report: Report,
    pub rounds: Vec<Round>,
    pub stop: Stop,
    /// Model calls of the agent's own runs.
    pub run_calls: u32,
    /// Builder calls (one per fix).
    pub builder_calls: u32,
    /// What each fix changed, as the builder said it.
    pub fixes: Vec<String>,
    /// The version of the agent to go back to, when the last fix made it worse.
    pub restore: Option<i64>,
}

/// What a fix gave back.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Fixed {
    /// What the builder changed, in plain words.
    pub summary: String,
    /// The version the agent was before the fix.
    pub previous_version: i64,
}

/// Runs the loop. `run` runs the agent as it is now; `fix` is given the request to the builder and
/// gives what it changed, or `None` when it changed nothing.
pub async fn refine<Run, RunFuture, Fix, FixFuture>(
    expected: &[Facts],
    language: Language,
    limits: Limits,
    mut run: Run,
    mut fix: Fix,
) -> Outcome
where
    Run: FnMut() -> RunFuture,
    RunFuture: Future<Output = RunResult>,
    Fix: FnMut(String) -> FixFuture,
    FixFuture: Future<Output = Option<Fixed>>,
{
    let mut outcome = Outcome {
        report: Report::default(),
        rounds: Vec::new(),
        stop: Stop::Matched,
        run_calls: 0,
        builder_calls: 0,
        fixes: Vec::new(),
        restore: None,
    };
    let mut kept_previous: Option<i64> = None;
    loop {
        let result = run().await;
        outcome.run_calls += result.model_calls;
        if let Some(reason) = result.not_run {
            outcome.stop = Stop::NotRun(reason);
            return outcome;
        }
        let mut report = compare(expected, &result.produced);
        report.add_copied(copied_figures(&result.flow_yaml, expected));
        let percent = report.percent();
        let worse = outcome.rounds.last().is_some_and(|last| percent < last.percent);
        outcome.rounds.push(Round { percent, gaps: report.gaps.len() });
        if worse {
            outcome.stop = Stop::Worse;
            outcome.restore = kept_previous;
            return outcome;
        }
        outcome.report = report;
        if outcome.report.passed() {
            outcome.stop = Stop::Matched;
            return outcome;
        }
        if outcome.fixes.len() >= usize::from(limits.max_fixes) {
            outcome.stop = Stop::OutOfFixes;
            return outcome;
        }
        if outcome.run_calls + outcome.builder_calls >= limits.max_model_calls {
            outcome.stop = Stop::OutOfBudget;
            return outcome;
        }
        outcome.builder_calls += 1;
        let Some(fixed) = fix(outcome.report.fix_request(language)).await else {
            outcome.stop = Stop::NoChange;
            return outcome;
        };
        kept_previous = Some(fixed.previous_version);
        outcome.fixes.push(fixed.summary);
    }
}

#[cfg(test)]
mod tests;
