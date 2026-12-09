//! The agent a measure built, run to the end with no real model.
//!
//! The runs of rounds 18 to 20 never finished: the measuring harness gave a filter input a value the data does not
//! hold (`Aurora Run` for a column of `AuroraRun.id`), so the run read no row and stopped at its own check. This runs
//! the agent that round 20 built (`round20_fixtures/p2-agent.yaml`, its final document) the way the Test form of the
//! app does: the inputs the harness now takes from the data, the plugins the agent uses installed on this computer, a
//! scripted model for the narrative step, and a click on Approve. It needs the synthetic dataset of the measures
//! (`GRAPHRT_REPORT_DATA`), the `duckdb`, `excel-csv`, `local-files` and `pptx-template` plugins in the app's data
//! folder and Node.js; without them it says so and passes, as the other tests that need a computer's own plugins do.

use std::path::PathBuf;
use std::sync::Arc;

use graphrt_llm::mock::MockModel;
use graphrt_llm::ChatModel;

use super::report::{data_dir_if_set, report_inputs, run_report};
use crate::agent_files::AgentFiles;
use crate::credentials::CredentialStore;
use crate::engine::{ModelRegistrySource, RunEventPayload, RunEventSink, RunManager};
use crate::error::AppResult;
use crate::storage::models::{AgentKind, NewAgent};
use crate::storage::Database;

/// The document round 20 saved: its deck map is a list, which the plugin refuses ("template map must be a mapping").
const AGENT_AS_SAVED: &str = include_str!("../round20_fixtures/p2-agent.yaml");
/// The same document after the repair round the builder now sends for that map (a mapping with `slides`).
const AGENT: &str = include_str!("../round20_fixtures/p2-agent-repaired.yaml");

#[derive(Debug)]
struct Quiet;

impl RunEventSink for Quiet {
    fn send(&self, _payload: RunEventPayload) {}
}

/// Serves the scripted model as `openai` (the provider of the fixture's model step).
#[derive(Debug)]
struct Scripted(Arc<dyn ChatModel>);

impl ModelRegistrySource for Scripted {
    fn build_registry(&self, _credentials: &CredentialStore, _db: &Database) -> AppResult<graphrt_llm::ModelRegistry> {
        Ok(graphrt_llm::ModelRegistry::new().with("openai", self.0.clone()))
    }
}

/// What the narrative step answers: the entries and the summary its schema asks for, with no figure of its own.
fn narrative() -> String {
    serde_json::json!({
        "summary": "The CRM channels of the month are reported per country below.",
        "items": [{"title": "Indonesia", "status": "Email and WhatsApp both delivered messages this month."}]
    })
    .to_string()
}

fn plugin_folder(name: &str) -> PathBuf {
    PathBuf::from(std::env::var("HOME").unwrap_or_default()).join(".local/share/com.graphrt.desktop/plugins").join(name)
}

#[tokio::test(flavor = "multi_thread")]
async fn the_agent_of_round_20_runs_to_a_filled_deck_with_inputs_taken_from_the_data() {
    let _lock = crate::plugins::tests::ACTIVE_SNAPSHOT_LOCK.lock().await;
    let plugins = ["duckdb", "excel-csv", "local-files", "pptx-template"];
    let (Some(data), true) =
        (data_dir_if_set(), plugins.iter().all(|name| plugin_folder(name).join("graphrt-plugin.json").is_file()))
    else {
        eprintln!("the dataset or a plugin of the agent is not on this computer: skipped");
        return;
    };
    if std::process::Command::new("node").arg("--version").output().is_err() {
        eprintln!("node is not installed here: skipped");
        return;
    }
    let rig = crate::plugins::tests::Fixture::new();
    for name in plugins {
        rig.service.link_project_plugin(&plugin_folder(name)).await.unwrap();
    }
    rig.service.activate();

    let db = Arc::new(Database::open_in_memory().unwrap());
    let credentials = Arc::new(CredentialStore::in_memory());
    credentials.set_api_key(crate::credentials::ModelProvider::Openai, "sk-test").unwrap();
    let model = Arc::new(MockModel::new((0..4).map(|_| MockModel::text(&narrative())).collect()));
    let files = tempfile::tempdir().unwrap();
    let runs = RunManager::new(db.clone(), credentials, Arc::new(Quiet))
        .with_model_registry_source(Arc::new(Scripted(model)))
        .with_agent_files(Arc::new(AgentFiles::new(files.path())));
    let agent = db
        .create_agent(NewAgent {
            name: "Round 20".into(),
            kind: AgentKind::Task,
            description: "monthly CRM report".into(),
            flow_yaml: AGENT.into(),
        })
        .unwrap();

    // What round 20 saved is sent back at build time now: its map is a list.
    let problem = super::super::deck_map::map_problem(&crate::deck_map::maps_as_objects(AGENT_AS_SAVED), &[])
        .expect("the saved map is a problem");
    assert!(problem.contains("is a list") && problem.contains("`version: 1` and `slides:`"), "{problem}");

    let inputs = report_inputs(&agent.flow_yaml, &data);
    assert_eq!(inputs["df"], "AuroraRun.id", "the filter input is a value the DF column holds: {inputs}");
    let out = tempfile::tempdir().unwrap();
    let (_, outcome) = run_report(&db, &runs, &rig.service, &agent, inputs, &data, out.path()).await.unwrap();

    assert_eq!(outcome.status, "succeeded", "{:?} {:?}", outcome.error, outcome.questions);
    assert!(outcome.questions.iter().any(|question| question.contains("Approve")), "{:?}", outcome.questions);
    let deck = outcome.outputs["deck"].to_string();
    assert!(deck.contains(".pptx"), "the run made a deck: {}", outcome.outputs);
    eprintln!("RUN-OUTPUTS {}", outcome.outputs);
    crate::plugins::active::publish(None);
}
