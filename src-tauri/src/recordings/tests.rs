use super::*;

fn store() -> (tempfile::TempDir, RecordingStore) {
    let home = tempfile::tempdir().unwrap();
    let store = RecordingStore::new(home.path());
    (home, store)
}

#[test]
fn an_id_that_is_not_a_run_id_never_becomes_a_path() {
    let (_home, store) = store();
    for bad in ["", "../x", "a/b", "a\\b", "x.jsonl", "a b"] {
        assert!(store.file_for(bad).is_err(), "{bad}");
        assert!(!store.has(bad));
    }
    assert!(store.file_for("3f2a-run_1").is_ok());
}

#[test]
fn a_run_without_a_recording_says_so() {
    let (_home, store) = store();
    let info = store.describe("run-1").unwrap();
    assert!(!info.saved);
    assert_eq!(info.model_calls, 0);
    assert!(matches!(store.load("run-1"), Err(AppError::NotFound(_))));
    assert!(matches!(store.begin_replay("run-1", Vec::new()), Err(AppError::NotFound(_))));
}

#[test]
fn a_replay_note_names_the_run_it_replays_and_goes_with_the_recording() {
    let (_home, store) = store();
    store.mark_replay("run-2", "run-1").unwrap();
    assert_eq!(store.replay_of("run-2").as_deref(), Some("run-1"));
    assert!(store.mark_replay("run-3", "../x").is_err());
    store.delete("run-2").unwrap();
    assert_eq!(store.replay_of("run-2"), None);
    store.delete("run-2").unwrap();
}

#[test]
fn a_recording_opened_before_its_run_has_an_id_is_found_by_the_runs_id() {
    let (_home, store) = store();
    let session = store.begin_record("early-id", Vec::new()).unwrap();
    drop(session);
    store.link("early-id", "run-9").unwrap();
    assert!(store.has("run-9"));
    assert!(store.describe("run-9").unwrap().saved);
    store.delete("run-9").unwrap();
    assert!(!store.has("run-9"));
    assert!(!store.has("early-id"));
}
