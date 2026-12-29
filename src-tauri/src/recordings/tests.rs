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

/// Every built-in step kind is either plain (it runs in the test of a cheaper model) or played from
/// the recording there. A kind graphrt adds is played (so a new kind never goes out by accident);
/// this list says which ones are, so a new one is looked at.
#[test]
fn the_test_of_a_cheaper_model_plays_every_built_in_step_that_reaches_out() {
    use super::trial::{recorded_kinds, APPROVAL_KINDS, PLAIN_KINDS};
    let registry = crate::flow::builtin_node_registry();
    let recorded = recorded_kinds(&registry);
    let expected: std::collections::BTreeSet<String> =
        ["code", "http-request", "knowledge-index", "knowledge-list", "knowledge-retrieval", "system-one", "workflow"]
            .into_iter()
            .map(str::to_owned)
            .collect();
    assert_eq!(recorded, expected, "built-in kinds played from the recording in the test");
    // `document-extractor` is a plugin step on this app's graphrt: played like every plugin step.
    // `system-one` may call a service of its own, not the guarded models: a normal recording does
    // not keep it, so the test stops there.
    for kind in instrument::WHOLE_KINDS {
        assert!(!PLAIN_KINDS.contains(&kind) && !APPROVAL_KINDS.contains(&kind), "{kind}");
    }
}

/// A name in the list of plain kinds counts only for a built-in kind: a plugin step with such a
/// name is still played, and every name in the list is a kind of this build.
#[test]
fn every_plain_kind_is_a_built_in_kind_and_a_plugin_kind_of_that_name_is_still_played() {
    use super::trial::{recorded_kinds, APPROVAL_KINDS, PLAIN_KINDS};
    let builtin = crate::flow::builtin_node_registry();
    let kinds: Vec<&str> = builtin.kinds().collect();
    for kind in PLAIN_KINDS.iter().chain(APPROVAL_KINDS.iter()) {
        assert!(kinds.contains(kind), "{kind} is not a built-in kind of this build");
    }
    // `typesafe` was in the list once and is no step kind of this build: a plugin may own it.
    let mut with_plugin = graphrt_core::Registry::new();
    with_plugin.register("typesafe", |doc| Err(graphrt_core::node::ConfigError::new(doc, "a plugin step")));
    assert!(recorded_kinds(&with_plugin).contains("typesafe"));
}

/// The test calls only the tried model at the provider of the test: the same model name at
/// another connected provider (the summary model of a context window, for example) is not called.
#[tokio::test]
async fn the_same_model_name_at_another_provider_is_never_called() {
    use graphrt_llm::mock::MockModel;
    use graphrt_llm::{ChatModel, ChatRequest, ModelRegistry};
    let openai = Arc::new(MockModel::new(vec![MockModel::text("from openai")]));
    let azure = Arc::new(MockModel::new(vec![MockModel::text("from azure")]));
    let mut models = ModelRegistry::new()
        .with("openai", openai.clone() as Arc<dyn ChatModel>)
        .with("azure-openai", azure.clone() as Arc<dyn ChatModel>);
    let (home, _store) = store();
    let session = Session::open(&home.path().join("trial.jsonl"), Mode::Record, Rules::new(&[], &[]), None).unwrap();
    let guard = super::trial::TrialGuard::new("openai", "gpt-4o-mini");
    super::trial::guard_models(&mut models, &session, &guard);

    let call = |provider: &str, name: &str| {
        let model = models.get(provider).unwrap();
        let request = ChatRequest::new(name, Vec::new());
        async move { model.chat(request).await.map(|_| ()) }
    };
    assert!(call("openai", "gpt-4o-mini").await.is_ok(), "the tried model at the provider of the test goes out");
    let elsewhere =
        tokio::time::timeout(std::time::Duration::from_millis(50), call("azure-openai", "gpt-4o-mini")).await;
    assert!(elsewhere.is_err(), "the call waits for the abort");
    // On Graphrt Credit the part before the slash names another provider behind the router.
    let prefixed =
        tokio::time::timeout(std::time::Duration::from_millis(50), call("openai", "azure/gpt-4o-mini")).await;
    assert!(prefixed.is_err(), "another model with the same last name waits for the abort");
    assert_eq!(azure.requests().len(), 0, "the other provider gets nothing");
    assert_eq!(openai.requests().len(), 1);
    assert_eq!(guard.stopped().map(|stop| stop.why), Some(super::trial::StopWhy::OtherModel));
}
