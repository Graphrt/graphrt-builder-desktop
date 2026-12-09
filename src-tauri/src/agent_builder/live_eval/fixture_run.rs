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
/// The final document of round 21's p2 (five turns), which stopped at `pii_detected: 1 card`: the numbers hold floats
/// such as 0.08960000000000001 that pass the Luhn check.
const AGENT_ROUND21: &str = include_str!("../round21_fixtures/p2-agent.yaml");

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

/// The same agent after the app's own rules for the deck are merged into the model's map: the slide of each country
/// and the tables of the deck, filled from the template workbook, beside the model's rule for the overall paragraph.
#[tokio::test(flavor = "multi_thread")]
async fn the_apps_rules_for_the_deck_are_merged_with_the_models_map_and_the_run_fills_more_of_it() {
    let _lock = crate::plugins::tests::ACTIVE_SNAPSHOT_LOCK.lock().await;
    let plugins = ["duckdb", "excel-csv", "local-files", "pptx-template"];
    let (Some(data), true) =
        (data_dir_if_set(), plugins.iter().all(|name| plugin_folder(name).join("graphrt-plugin.json").is_file()))
    else {
        eprintln!("the dataset or a plugin of the agent is not on this computer: skipped");
        return;
    };
    let paths: Vec<String> = [
        "template-detail-report.xlsx",
        "monthly-segment-campaign.xlsx",
        "raw-transactions.csv",
        "sku-2026-10.parquet",
        "aurora-mbr-2026-09.pptx",
    ]
    .iter()
    .map(|name| data.join(name).display().to_string())
    .collect();
    let attached = super::super::file_structure::attached_files_note(&paths).await.unwrap().unwrap();
    let rig = crate::plugins::tests::Fixture::new();
    for name in plugins {
        rig.service.link_project_plugin(&plugin_folder(name)).await.unwrap();
    }
    rig.service.activate();
    crate::plugins::active::publish_catalog(Some(Arc::new(crate::plugins::tests::report_catalog())));
    let merged = super::super::deck_narrative_map::add_narrative_map(
        AGENT.to_owned(),
        &attached.files,
        super::super::language::Language::English,
    );
    let merged = super::super::deck_tables::add_table_fill(merged, &attached.files);
    crate::plugins::active::publish_catalog(None);
    assert!(merged.contains("overall performance of each country"), "the app's rule is in the map");
    assert!(merged.contains("Overall performance:"), "the model's rule stays");

    // The run: the narrative gives an entry per country with the deck's code.
    let db = Arc::new(Database::open_in_memory().unwrap());
    let credentials = Arc::new(CredentialStore::in_memory());
    credentials.set_api_key(crate::credentials::ModelProvider::Openai, "sk-test").unwrap();
    let items: Vec<serde_json::Value> = ["ID", "PH", "MY", "SG"]
        .iter()
        .map(|code| {
            serde_json::json!({ "title": format!("Country {code}"), "status": format!("{code} had a good month."), "code": code })
        })
        .collect();
    let answer = serde_json::json!({
        "summary": "The CRM channels of the month are reported per country below.",
        "items": items
    })
    .to_string();
    let model = Arc::new(MockModel::new((0..4).map(|_| MockModel::text(&answer)).collect()));
    let files = tempfile::tempdir().unwrap();
    let runs = RunManager::new(db.clone(), credentials, Arc::new(Quiet))
        .with_model_registry_source(Arc::new(Scripted(model)))
        .with_agent_files(Arc::new(AgentFiles::new(files.path())));
    let agent = db
        .create_agent(NewAgent {
            name: "Round 20 merged".into(),
            kind: AgentKind::Task,
            description: "monthly CRM report".into(),
            flow_yaml: merged,
        })
        .unwrap();
    let inputs = report_inputs(&agent.flow_yaml, &data);
    let out = tempfile::tempdir().unwrap();
    let (_, outcome) = run_report(&db, &runs, &rig.service, &agent, inputs, &data, out.path()).await.unwrap();
    assert_eq!(outcome.status, "succeeded", "{:?}", outcome.error);
    let flags = outcome.outputs["flags"].as_array().cloned().unwrap_or_default();
    let unchanged: Vec<String> = flags
        .iter()
        .filter(|flag| flag["code"] == "unchanged_text")
        .map(|flag| format!("slide {}: {}", flag["slide"], flag["message"].as_str().unwrap_or_default()))
        .collect();
    // The month of the title slide and the figures of the CRM table of slide 2 (the data this agent has) are filled.
    assert!(!unchanged.iter().any(|flag| flag.starts_with("slide 1:")), "the month is filled: {unchanged:?}");
    assert!(!unchanged.iter().any(|flag| flag.contains("\"CRM Table\"")), "the CRM table is filled: {unchanged:?}");
    // The tables of New vs Existing and Uplift are filled from their sheets (round 22: both were left as last month's).
    assert!(!unchanged.iter().any(|flag| flag.contains("\"New vs Existing\"")), "New vs Existing: {unchanged:?}");
    assert!(
        !unchanged.iter().any(|flag| flag.starts_with("slide 2:") && flag.contains("218359.08")),
        "the Total Sales row of Uplift is filled: {unchanged:?}"
    );
    // The number format of a cell is the template cell's: read from the deck the run made.
    let deck_path = outcome.outputs["deck"].as_str().unwrap_or_default().to_owned();
    let archive = std::fs::File::open(&deck_path).unwrap();
    let mut zip = zip::ZipArchive::new(archive).unwrap();
    let mut cells = String::new();
    {
        use std::io::Read;
        let mut slide = zip.by_name("ppt/slides/slide2.xml").unwrap();
        slide.read_to_string(&mut cells).unwrap();
    }
    let texts: Vec<&str> = cells.split("<a:t>").skip(1).filter_map(|part| part.split("</a:t>").next()).collect();
    eprintln!("SLIDE2-TEXTS {texts:?}");
    assert!(texts.iter().any(|text| text.ends_with('%') || text.contains(',') || text.starts_with("USD")), "{texts:?}");
    eprintln!("MERGED-UNCHANGED {} {:?}", unchanged.len(), &unchanged[..unchanged.len().min(60)]);
    crate::plugins::active::publish(None);
}

/// Round 21 stopped both agents at the narrative step, on `0.08960000000000001` of the facts read as a card. With the
/// detector fixed (graphrt `is_decimal_part`) the run goes through the model step to the approval, and the deck is made.
#[tokio::test(flavor = "multi_thread")]
async fn the_agent_of_round_21_is_no_longer_stopped_by_a_float_taken_for_a_card() {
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
    // Answers in the order of the steps: the narrative (an entry per country with the deck's code), then the email.
    let narrative = serde_json::json!({
        "summary": "The CRM channels of the month are reported per country below.",
        "items": [{"title": "Indonesia", "status": "Email and WhatsApp both delivered messages this month.", "overall": "Both channels delivered.", "campaign": "", "segment": "", "sku": "", "code": "ID"}]
    })
    .to_string();
    let email =
        serde_json::json!({"subject": "CRM report October", "body": "The report is ready and the deck is attached."})
            .to_string();
    let model = Arc::new(MockModel::new(vec![
        MockModel::text(&narrative),
        MockModel::text(&email),
        MockModel::text(&narrative),
        MockModel::text(&email),
    ]));
    let files = tempfile::tempdir().unwrap();
    let runs = RunManager::new(db.clone(), credentials, Arc::new(Quiet))
        .with_model_registry_source(Arc::new(Scripted(model)))
        .with_agent_files(Arc::new(AgentFiles::new(files.path())));
    let flow = AGENT_ROUND21
        .replace("provider: graphrt", "provider: openai")
        .replace("name: graphrt-auto", "name: gpt-4o-mini");
    let agent = db
        .create_agent(NewAgent {
            name: "Round 21".into(),
            kind: AgentKind::Task,
            description: "monthly CRM report".into(),
            flow_yaml: flow,
        })
        .unwrap();
    let inputs = report_inputs(&agent.flow_yaml, &data);
    let out = tempfile::tempdir().unwrap();
    let (_, outcome) = run_report(&db, &runs, &rig.service, &agent, inputs, &data, out.path()).await.unwrap();
    assert_ne!(outcome.error.as_deref().map(|error| error.contains("pii_detected")), Some(true), "{:?}", outcome.error);
    eprintln!("R21-RUN status {} error {:?} questions {:?}", outcome.status, outcome.error, outcome.questions);
    eprintln!("R21-OUTPUTS {}", outcome.outputs);
    assert_eq!(outcome.status, "succeeded", "{:?} {:?}", outcome.error, outcome.questions);
    assert!(outcome.outputs["deck"].to_string().contains(".pptx"), "{}", outcome.outputs);
    crate::plugins::active::publish(None);
}
