//! The check of a changed agent against the runs it already made: the recordings of its last good runs are played again
//! with the changed document (phase 4 of the agent harness audit).
//!
//! A run that was kept as a recording (Settings, "Record runs", or "Run again and keep a recording") holds the answers of
//! its models and tools. Played again with the changed agent, every step that was there before gets the same answers, so
//! what the run made depends only on the change: a fixed step that now fails, a reference to a step that is gone. That is
//! what a change of an agent step (`agent`, its free text) needs to be checked by: what the run makes, not the path the
//! model took. No model and no tool is called: a step whose call the recording does not have (a new model step, a changed
//! prompt) leaves the run unproven, never a failure.
//!
//! At most [`MAX_RECORDED_RUNS`] runs, the newest, of any version of the agent.

use graphrt_heal::{Role, Status};

use super::super::language::Language;
use crate::engine::RunManager;
use crate::error::AppResult;
use crate::heal::case::recorded_good_cases;
use crate::heal::{status_of, ReplayVerifier};
use crate::storage::models::Agent;
use crate::storage::Database;

/// Most recorded runs played again after one change.
pub const MAX_RECORDED_RUNS: usize = 2;

/// How one recorded run went with the changed agent.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ReplayOutcome {
    /// It still runs to its end.
    Finished,
    /// A step now fails.
    Failed { step: String, error: String },
    /// It could not be followed to its end (a call the recording does not have, a question for a person).
    Unproven { reason: String },
}

/// One recorded run played again.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RecordedRunCheck {
    pub run_id: String,
    pub outcome: ReplayOutcome,
}

impl From<Status> for ReplayOutcome {
    fn from(status: Status) -> Self {
        match status {
            Status::Passed => Self::Finished,
            Status::Failed { node, error } => Self::Failed { step: node, error },
            Status::Unproven { reason } => Self::Unproven { reason },
        }
    }
}

/// Plays the newest good recorded runs of `agent` again with its current document. Empty when runs are not recorded on
/// this computer or the agent has no recorded good run.
///
/// # Errors
/// Storage errors.
pub async fn check_recorded_runs(runs: &RunManager, db: &Database, agent: &Agent) -> AppResult<Vec<RecordedRunCheck>> {
    let Some(store) = runs.recordings() else { return Ok(Vec::new()) };
    let cases = recorded_good_cases(db, store, &agent.id, None, Role::Previous, MAX_RECORDED_RUNS)?;
    if cases.is_empty() {
        return Ok(Vec::new());
    }
    let verifier =
        ReplayVerifier { runs, store, agent, cases: &cases, secrets: runs.recording_secrets_for(&agent.flow_yaml) };
    let mut checks = Vec::with_capacity(cases.len());
    for case in &cases {
        // A document that does not even start is a failure of the change, not of the check.
        let outcome = match verifier.observe(&agent.flow_yaml, case).await {
            Ok(observation) => ReplayOutcome::from(status_of(&observation)),
            Err(error) => ReplayOutcome::Failed { step: String::new(), error: error.to_string() },
        };
        checks.push(RecordedRunCheck { run_id: case.run_id.clone(), outcome });
    }
    Ok(checks)
}

/// [`chat_note`] in the language of the change `instruction` of an agent described as `description`.
pub fn chat_note_for_change(checks: &[RecordedRunCheck], instruction: &str, description: &str) -> Option<String> {
    chat_note(checks, super::super::language::of_change(instruction, description))
}

/// What the builder chat says about the replays, `None` when there was none. A failure is named with its step; a run
/// that could not be followed is said once, so the person knows it was not proved.
pub(crate) fn chat_note(checks: &[RecordedRunCheck], language: Language) -> Option<String> {
    if checks.is_empty() {
        return None;
    }
    let failed: Vec<(&str, &str)> = checks
        .iter()
        .filter_map(|check| match &check.outcome {
            ReplayOutcome::Failed { step, error } => Some((step.as_str(), error.as_str())),
            _ => None,
        })
        .collect();
    let finished = checks.iter().filter(|check| check.outcome == ReplayOutcome::Finished).count();
    let unproven = checks.len() - finished - failed.len();
    let indonesian = language == Language::Indonesian;
    let mut sentences = Vec::new();
    if let Some((step, error)) = failed.first() {
        let error = crate::agent_builder::test_run::runner::short(error);
        sentences.push(match (indonesian, step.is_empty()) {
            (true, false) => {
                format!("Perubahan ini membuat langkah `{step}` gagal saat run yang terekam diputar ulang: {error}.")
            }
            (true, true) => format!("Perubahan ini membuat run yang terekam gagal saat diputar ulang: {error}."),
            (false, false) => {
                format!("This change makes step `{step}` fail when a recorded run is played again: {error}.")
            }
            (false, true) => format!("This change makes a recorded run fail when it is played again: {error}."),
        });
    }
    if finished > 0 {
        sentences.push(if indonesian {
            format!(
                "{finished} run yang terekam tetap selesai dengan perubahan ini (diputar ulang tanpa memanggil model)."
            )
        } else {
            format!("{finished} recorded run(s) still finish with this change (played again without calling a model).")
        });
    }
    if unproven > 0 {
        sentences.push(if indonesian {
            format!(
                "{unproven} run yang terekam tidak bisa diikuti sampai akhir: langkah yang berubah butuh jawaban baru."
            )
        } else {
            format!("{unproven} recorded run(s) could not be followed to the end: a changed step needs new answers.")
        });
    }
    Some(sentences.join(" "))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn check(outcome: ReplayOutcome) -> RecordedRunCheck {
        RecordedRunCheck { run_id: "r1".into(), outcome }
    }

    #[test]
    fn the_chat_names_the_step_that_now_fails_and_how_many_still_finish() {
        let checks = [
            check(ReplayOutcome::Failed {
                step: "format".into(),
                error: "TypeError: amount.value is undefined".into(),
            }),
            check(ReplayOutcome::Finished),
        ];
        let note = chat_note(&checks, Language::English).unwrap();
        assert!(note.starts_with("This change makes step `format` fail"), "{note}");
        assert!(note.contains("1 recorded run(s) still finish"), "{note}");
        let id = chat_note(&checks, Language::Indonesian).unwrap();
        assert!(id.starts_with("Perubahan ini membuat langkah `format` gagal"), "{id}");
    }

    #[test]
    fn an_unproven_run_is_said_and_no_recording_says_nothing() {
        let note =
            chat_note(&[check(ReplayOutcome::Unproven { reason: "a new model call".into() })], Language::English);
        assert!(note.is_some_and(|note| note.contains("could not be followed to the end")));
        assert_eq!(chat_note(&[], Language::English), None);
    }

    #[test]
    fn graphrt_heal_s_statuses_become_outcomes() {
        assert_eq!(ReplayOutcome::from(Status::Passed), ReplayOutcome::Finished);
        assert_eq!(
            ReplayOutcome::from(Status::Failed { node: "a".into(), error: "b".into() }),
            ReplayOutcome::Failed { step: "a".into(), error: "b".into() }
        );
    }
}
