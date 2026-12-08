//! Recording a run, playing it again with no model, and comparing two recordings.

use super::*;
use crate::recordings::compare::compare_runs;
use crate::recordings::RecordingStore;

pub(super) fn recording_harness(answers: &[&str], home: &tempfile::TempDir) -> Harness {
    let mut harness = harness_with_answers(answers);
    harness.runs = harness.runs.with_recordings(Arc::new(RecordingStore::new(home.path())));
    harness
}

async fn record(harness: &Harness, agent_id: &str, question: &str) -> crate::storage::models::Run {
    let run = harness
        .runs
        .start_run_recorded(agent_id, RunTrigger::Manual, json!({"question": question}), RecordingRequest::Record)
        .await
        .unwrap();
    wait_for_status(&harness.sink, &run.id, RunStatus::Succeeded).await;
    run
}

#[tokio::test]
async fn a_recorded_run_is_played_again_without_calling_the_model() {
    let home = tempfile::tempdir().unwrap();
    let harness = recording_harness(&["Rust is a systems language."], &home);
    let agent = create_agent(&harness.db, SIMPLE_ANSWER);
    let recorded = record(&harness, &agent.id, "What is Rust?").await;

    let store = harness.runs.recordings().unwrap().clone();
    let info = store.describe(&recorded.id).unwrap();
    assert!(info.saved);
    assert_eq!(info.model_calls, 1);
    assert!(info.replay_of.is_none());

    // The model of the replay has no answer left: a replay that called it would fail.
    let replaying = recording_harness(&[], &home);
    // The same database, so the replay finds the run it replays.
    let manager = RunManager::new(harness.db.clone(), harness.credentials.clone(), replaying.sink.clone())
        .with_model_registry_source(Arc::new(FixedModelSource { model: Arc::new(MockModel::new(Vec::new())) }))
        .with_recordings(store.clone());
    let replay = manager
        .start_run_recorded(
            &agent.id,
            RunTrigger::Manual,
            json!({"question": "What is Rust?"}),
            RecordingRequest::Replay { source_run_id: recorded.id.clone() },
        )
        .await
        .unwrap();
    wait_for_status(&replaying.sink, &replay.id, RunStatus::Succeeded).await;

    let finished = harness.db.get_run(&replay.id).unwrap();
    assert_eq!(finished.outputs.unwrap()["result"], json!("Rust is a systems language."));
    assert_eq!(store.replay_of(&replay.id).as_deref(), Some(recorded.id.as_str()));
    assert!(!store.has(&replay.id), "a replay keeps no recording of its own");
}

#[tokio::test]
async fn a_replay_of_a_run_without_a_recording_is_refused() {
    let home = tempfile::tempdir().unwrap();
    let harness = recording_harness(&["Answer."], &home);
    let agent = create_agent(&harness.db, SIMPLE_ANSWER);
    let plain = harness.runs.start_run(&agent.id, RunTrigger::Manual, json!({"question": "q"})).await.unwrap();
    wait_for_status(&harness.sink, &plain.id, RunStatus::Succeeded).await;

    let refused = harness
        .runs
        .start_run_recorded(
            &agent.id,
            RunTrigger::Manual,
            json!({"question": "q"}),
            RecordingRequest::Replay { source_run_id: plain.id },
        )
        .await;
    assert!(matches!(refused, Err(AppError::NotFound(_))), "{refused:?}");
}

#[tokio::test]
async fn two_recordings_with_other_answers_are_not_identical() {
    let home = tempfile::tempdir().unwrap();
    let harness = recording_harness(&["First answer.", "Second answer."], &home);
    let agent = create_agent(&harness.db, SIMPLE_ANSWER);
    let first = record(&harness, &agent.id, "What is Rust?").await;
    let second = record(&harness, &agent.id, "What is Rust?").await;

    let store = harness.runs.recordings().unwrap();
    let same = compare_runs(store, &first.id, &first.id).unwrap();
    assert!(same.identical);
    let different = compare_runs(store, &first.id, &second.id).unwrap();
    assert!(!different.identical);
    let changed = different.steps.iter().find(|step| !step.same).expect("a step differs");
    assert!(changed.changes.iter().any(|change| change.answer.is_some()), "{changed:?}");
}

#[tokio::test]
async fn every_run_is_recorded_when_settings_say_so() {
    let home = tempfile::tempdir().unwrap();
    let harness = recording_harness(&["One.", "Two."], &home);
    let agent = create_agent(&harness.db, SIMPLE_ANSWER);
    let before = harness.runs.start_run(&agent.id, RunTrigger::Manual, json!({"question": "q"})).await.unwrap();
    wait_for_status(&harness.sink, &before.id, RunStatus::Succeeded).await;
    let store = harness.runs.recordings().unwrap();
    assert!(!store.has(&before.id));

    let settings = crate::desktop::app_settings::AppSettings { record_runs: true, ..Default::default() };
    settings.save(&harness.db).unwrap();
    let after = harness.runs.start_run(&agent.id, RunTrigger::Manual, json!({"question": "q"})).await.unwrap();
    wait_for_status(&harness.sink, &after.id, RunStatus::Succeeded).await;
    assert!(store.has(&after.id));
}
