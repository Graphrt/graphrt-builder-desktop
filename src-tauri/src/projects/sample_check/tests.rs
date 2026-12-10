use std::sync::Arc;

use graphrt_llm::mock::MockModel;
use graphrt_llm::replay::{ReplayMode, ReplayModel};
use graphrt_llm::ChatModel;

use super::*;
use crate::credentials::CredentialStore;
use crate::engine::{ModelRegistrySource, RunEventPayload, RunEventSink, RunManager};
use crate::recordings::RecordingRequest;
use crate::storage::models::{Agent, AgentKind, NewAgent, RunTrigger};

const FLOW: &str = r#"version: "1"
name: crm
graph:
  nodes:
    - id: start
      type: start
      variables:
        - { variable: month, type: text-input, required: true, label: Month }
        - { variable: transactions, type: file, required: true, label: Transactions CSV }
        - { variable: deck, type: file, required: true, label: Deck }
    - id: numbers
      type: duckdb.query
      tables:
        tx:
          path: "uploads/{{#start.transactions#}}"
          keep_columns: [ordertime, GMV, customer_email]
          hash_columns: [customer_email]
          drop_columns: [telephone]
      sql: "SELECT 1 AS n FROM tx WHERE month = $month -- read_csv('config/markets.csv')"
      params: { month: "{{#start.month#}}" }
    - { id: end, type: end }
  edges:
    - { source: start, target: numbers }
    - { source: numbers, target: end }
"#;

const CSV: &str = "ordertime,GMV,customer_email,telephone,notes\n2026-10-01,10.5,budi@contoh.test,0812,\"a, b\"\n2026-10-02,20,ani@contoh.test,0813,x\n";

/// A recordings folder that holds nothing.
fn no_recordings() -> RecordingStore {
    RecordingStore::new(std::path::Path::new("/nonexistent-recordings"))
}

struct Rig {
    db: Database,
    _data: tempfile::TempDir,
    inputs: tempfile::TempDir,
    agent: Agent,
}

fn make_rig(succeeded: bool) -> (Rig, String) {
    let db = Database::open_in_memory().unwrap();
    let data = tempfile::tempdir().unwrap();
    let inputs = tempfile::tempdir().unwrap();
    std::fs::write(inputs.path().join("tx.csv"), CSV).unwrap();
    std::fs::write(inputs.path().join("deck.pptx"), "deck bytes").unwrap();
    let agent = db
        .create_agent(NewAgent {
            name: "CRM report".into(),
            kind: AgentKind::Task,
            description: String::new(),
            flow_yaml: FLOW.into(),
        })
        .unwrap();
    let agent = db.get_agent(&agent.id).unwrap();
    assert!(crate::projects::built::attach(&db, data.path(), &agent).unwrap().is_some());
    let run = db.insert_run(&agent.id, 1, RunTrigger::Manual).unwrap();
    db.save_run_inputs(
        &run.id,
        &serde_json::json!({
            "month": "2026-10",
            "transactions": inputs.path().join("tx.csv").display().to_string(),
            "deck": inputs.path().join("deck.pptx").display().to_string(),
        }),
    )
    .unwrap();
    if succeeded {
        db.finish_run(&run.id, RunStatus::Succeeded, Some(&serde_json::json!({})), None).unwrap();
    }
    (Rig { db, _data: data, inputs, agent }, run.id)
}

#[test]
fn a_csv_with_an_allowlist_is_reduced_and_a_deck_needs_consent() {
    let (rig, run) = make_rig(true);
    let plan = plan(&rig.db, &run).unwrap();
    let by_name = |name: &str| plan.files.iter().find(|file| file.name == name).unwrap().reduced;
    assert!(by_name("tx.csv"), "the CSV has keep_columns and hash_columns");
    assert!(!by_name("deck.pptx"));
    assert!(plan.needs_consent, "the deck is copied whole");
    assert_eq!(plan.eval_path, "tests/crm_report.sample.eval.yaml");
}

#[test]
fn the_sample_keeps_what_the_workflow_keeps_hashes_and_cuts_rows() {
    let rule = TableRule {
        keep: vec!["ordertime".into(), "GMV".into(), "customer_email".into()],
        hash: vec!["customer_email".into()],
        drop: vec!["telephone".into()],
    };
    let text = reduce_csv(CSV, ',', &rule);
    let rows = parse_csv(&text, ',');
    assert_eq!(rows[0], ["ordertime", "GMV", "customer_email"]);
    assert_eq!(rows.len(), 3);
    assert!(!text.contains("budi@contoh.test") && !text.contains("0812") && !text.contains("notes"), "{text}");
    assert_eq!(rows[1][2].len(), 16, "the email is a hash");
    assert_eq!(rows[1][2], hashed("budi@contoh.test"));
    let mut many = String::from("a,b\n");
    for index in 0..500 {
        many.push_str(&format!("{index},x\n"));
    }
    assert_eq!(
        parse_csv(&reduce_csv(&many, ',', &TableRule { keep: vec!["a".into()], ..TableRule::default() }), ',').len(),
        SAMPLE_ROWS + 1
    );
    // Quotes and commas inside a cell survive.
    let quoted = reduce_csv(CSV, ',', &TableRule { keep: vec!["notes".into()], ..TableRule::default() });
    assert!(quoted.contains("\"a, b\""), "{quoted}");
}

#[test]
fn nothing_is_written_without_consent_for_a_whole_copy_and_the_test_is_written_with_it() {
    let (rig, run) = make_rig(true);
    let refused = write(&rig.db, &no_recordings(), &run, false).unwrap_err();
    assert!(refused.to_string().contains("agree"), "{refused}");
    let folder = crate::projects::built::project_folder(&rig.db, &rig.agent.id).unwrap().unwrap();
    assert!(!folder.join("tests/data").join("tx.csv").exists(), "nothing was written");

    let written = write(&rig.db, &no_recordings(), &run, true).unwrap();
    assert!(written.paths.contains(&"tests/crm_report.sample.eval.yaml".to_owned()), "{written:?}");
    let sample = std::fs::read_to_string(folder.join("tests/data/tx.csv")).unwrap();
    assert!(!sample.contains("budi@contoh.test") && !sample.contains("0812"), "{sample}");
    assert_eq!(std::fs::read_to_string(folder.join("tests/data/deck.pptx")).unwrap(), "deck bytes");
    let eval = std::fs::read_to_string(folder.join("tests/crm_report.sample.eval.yaml")).unwrap();
    assert!(eval.contains("approved-run") && eval.contains("tests/data/tx.csv") && eval.contains("2026-10"), "{eval}");
    assert!(eval.contains("providers.sample.yaml"), "{eval}");
}

#[test]
fn a_csv_that_is_reduced_needs_no_consent() {
    let (rig, run) = make_rig(true);
    // Only the CSV: the deck input is not part of this run.
    let mut inputs = rig.db.get_run_inputs(&run).unwrap().unwrap();
    inputs.as_object_mut().unwrap().remove("deck");
    rig.db.save_run_inputs(&run, &inputs).unwrap();
    let plan = plan(&rig.db, &run).unwrap();
    assert!(!plan.needs_consent);
    assert!(write(&rig.db, &no_recordings(), &run, false).is_ok());
}

#[test]
fn a_run_that_did_not_succeed_or_a_file_too_large_is_refused() {
    let (rig, run) = make_rig(false);
    assert!(plan(&rig.db, &run).unwrap_err().to_string().contains("succeeded"));
    let (rig, run) = make_rig(true);
    let big = rig.inputs.path().join("deck.pptx");
    std::fs::write(&big, vec![0u8; usize::try_from(MAX_COPY_BYTES).unwrap() + 1]).unwrap();
    assert!(write(&rig.db, &no_recordings(), &run, true).unwrap_err().to_string().contains("too large"));
}

#[test]
fn the_sample_data_and_the_cassettes_are_not_in_what_leaves_the_app() {
    let (rig, run) = make_rig(true);
    write(&rig.db, &no_recordings(), &run, true).unwrap();
    let exported = crate::projects::built::export_files(&rig.db, &rig.agent.id).unwrap();
    assert!(
        exported.files.keys().all(|path| !path.starts_with("tests/")),
        "{:?}",
        exported.files.keys().collect::<Vec<_>>()
    );
}

#[test]
fn the_providers_file_replays_each_provider_the_workflow_uses() {
    let document: Json = serde_saphyr::from_str(
        "graph:\n  nodes:\n    - { id: a, type: llm, model: { provider: openai, name: m } }\n    - { id: b, type: llm, model: { provider: graphrt, name: auto } }\n",
    )
    .unwrap();
    let file = providers_file(&document);
    assert!(file.contains("OPENAI_API_KEY") && file.contains("mode: auto"), "{file}");
    assert!(file.contains("graphrt") && file.contains("mode: replay"), "{file}");
}

const ASK: &str = r#"version: "1"
name: ask
graph:
  nodes:
    - id: start
      type: start
      variables:
        - { variable: month, type: text-input, required: true, label: Month }
    - id: write
      type: llm
      model: { provider: openai, name: gpt-4o-mini }
      prompt_template: [{ role: user, text: "Write about {{#start.month#}}. LONG" }]
    - { id: end, type: end, outputs: [{ variable: text, value_selector: [write, text] }] }
  edges:
    - { source: start, target: write }
    - { source: write, target: end }
"#;

/// A model registry whose `openai` is the given model.
#[derive(Debug)]
struct As(Arc<dyn ChatModel>);

impl ModelRegistrySource for As {
    fn build_registry(&self, _: &CredentialStore, _: &Database) -> AppResult<graphrt_llm::ModelRegistry> {
        Ok(graphrt_llm::ModelRegistry::new().with("openai", self.0.clone()))
    }
}

#[derive(Debug)]
struct Quiet;

impl RunEventSink for Quiet {
    fn send(&self, _: RunEventPayload) {}
}

async fn finished(db: &Database, run_id: &str) -> crate::storage::models::Run {
    for _ in 0..200 {
        let run = db.get_run(run_id).unwrap();
        if !matches!(run.status, RunStatus::Running) {
            return run;
        }
        tokio::time::sleep(std::time::Duration::from_millis(50)).await;
    }
    panic!("the run did not end");
}

/// The cassettes of a recorded run answer the same run offline: no model is there to be asked.
#[tokio::test(flavor = "multi_thread")]
async fn a_recorded_run_gives_the_test_its_cassettes_and_they_answer_without_a_model() {
    let db = Arc::new(Database::open_in_memory().unwrap());
    let data = tempfile::tempdir().unwrap();
    let credentials = Arc::new(CredentialStore::in_memory());
    credentials.set_api_key(crate::credentials::ModelProvider::Openai, "sk-test").unwrap();
    // A report's instruction is long: it goes to a file of the project, which is what makes the agent a folder.
    let long = "Say only what the figures say, in short sentences. ".repeat(40);
    let flow = ASK.replace("LONG", &long).replace(
        "prompt_template: [{ role: user,",
        &format!("prompt_template: [{{ role: system, text: \"{long}\" }}, {{ role: user,"),
    );
    let agent = db
        .create_agent(NewAgent {
            name: "Ask".into(),
            kind: AgentKind::Task,
            description: String::new(),
            flow_yaml: flow,
        })
        .unwrap();
    let agent = db.get_agent(&agent.id).unwrap();
    assert!(crate::projects::built::attach(&db, data.path(), &agent).unwrap().is_some());
    let recordings = Arc::new(RecordingStore::new(data.path()));
    let manager = |model: Arc<dyn ChatModel>| {
        RunManager::new(db.clone(), credentials.clone(), Arc::new(Quiet))
            .with_model_registry_source(Arc::new(As(model)))
            .with_recordings(recordings.clone())
    };
    let inputs = serde_json::json!({ "month": "2026-10" });
    let answering: Arc<dyn ChatModel> = Arc::new(MockModel::new(vec![MockModel::text("October went well.")]));
    let run = manager(answering)
        .start_run_recorded(&agent.id, RunTrigger::Test, inputs.clone(), RecordingRequest::Record)
        .await
        .unwrap();
    let run = finished(&db, &run.id).await;
    assert_eq!(run.status, RunStatus::Succeeded, "{:?}", run.error_message);

    let written = write(&db, &recordings, &run.id, false).unwrap();
    let cassettes: Vec<&String> = written.paths.iter().filter(|path| path.starts_with("tests/cassettes/")).collect();
    assert_eq!(cassettes.len(), 1, "one model call, one cassette: {written:?}");

    // Only the cassettes answer: a request with another key would fail the run.
    let folder = crate::projects::built::project_folder(&db, &agent.id).unwrap().unwrap();
    let replay: Arc<dyn ChatModel> =
        Arc::new(ReplayModel::new(folder.join("tests/cassettes"), ReplayMode::Replay, None).unwrap());
    let again = manager(replay)
        .start_run_recorded(&agent.id, RunTrigger::Test, inputs, RecordingRequest::FollowSetting)
        .await
        .unwrap();
    let again = finished(&db, &again.id).await;
    assert_eq!(again.status, RunStatus::Succeeded, "{:?}", again.error_message);
    assert_eq!(again.outputs, run.outputs);
}
