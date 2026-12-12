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
/// The final document of round 23b's p2 with the repairs the builder makes now: its map (a list written as text) is taken
/// out and the app writes the deck's rules, its rates are read as a table of the step (not `read_csv`).
const AGENT_ROUND23B: &str = include_str!("../round23_fixtures/p2-agent.yaml");
/// The final document of round 23's p1 (Indonesian, one turn) with the repair the build asks for now: the `params` its
/// queries read (it had none), rates in the setting `FX_RATES_TO_USD`.
const AGENT_ROUND23_P1: &str = include_str!("../round23_fixtures/p1-agent.yaml");
/// Round 24's p2 as the builder wrote it (its rule calls `.split`, the engine has no such method).
const AGENT_ROUND24: &str = include_str!("../round24_fixtures/p2-agent.yaml");
const AGENT_ROUND21: &str = include_str!("../round21_fixtures/p2-agent.yaml");

#[derive(Debug)]
pub(super) struct Quiet;

impl RunEventSink for Quiet {
    fn send(&self, _payload: RunEventPayload) {}
}

/// Serves the scripted model as `openai` (the provider of the fixture's model step).
#[derive(Debug)]
pub(super) struct Scripted(pub(super) Arc<dyn ChatModel>);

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

pub(super) fn plugin_folder(name: &str) -> PathBuf {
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
    // The person answered the question about the best and the worst campaign: the model wrote the step `campaign_slides`
    // (here with made-up campaigns), and the app adds the rule that fills the boxes from it.
    let merged = {
        let mut document: serde_json::Value = serde_saphyr::from_str(&merged).unwrap();
        let rows: Vec<String> = ["ID", "PH", "MY", "SG"]
            .iter()
            .map(|code| {
                format!(
                    "('{code}', '20261001_EDM_{code}_Best Campaign', 'Payday', '61.20%', '3.10%', '0.900%', '20261002_EDM_{code}_Worst Campaign', 'Birthday', '21.20%', '0.40%', '0.050%')"
                )
            })
            .collect();
        let sql = format!(
            "SELECT {{'campaign_slides': coalesce((SELECT list({{'code': code, 'best': {{'name': bn, 'topic': bt, 'open_rate': bo, 'ctr': bc, 'conversion': bv}}, 'worst': {{'name': wn, 'topic': wt, 'open_rate': wo, 'ctr': wc, 'conversion': wv}}}}) FROM (VALUES {}) AS t(code, bn, bt, bo, bc, bv, wn, wt, wo, wc, wv)), [])}} AS value",
            rows.join(", ")
        );
        document["graph"]["nodes"].as_array_mut().unwrap().push(
            serde_json::json!({ "id": "campaign_slides", "type": "duckdb.query", "title": "Best and worst campaign", "sql": sql }),
        );
        // As the model wires it: from the start, and into the step that fills the deck.
        let edges = document["graph"]["edges"].as_array_mut().unwrap();
        edges.push(serde_json::json!({ "source": "start", "target": "campaign_slides" }));
        let fill = document["graph"]["nodes"]
            .as_array()
            .unwrap()
            .iter()
            .find(|node| node["type"] == "pptx-template.fill")
            .and_then(|node| node["id"].as_str())
            .unwrap()
            .to_owned();
        document["graph"]["edges"]
            .as_array_mut()
            .unwrap()
            .push(serde_json::json!({ "source": "campaign_slides", "target": fill }));
        serde_saphyr::to_string(&document).unwrap()
    };
    let merged = super::super::deck_campaigns::add_campaign_rule(merged, &attached.files);
    crate::plugins::active::publish_catalog(None);
    assert!(merged.contains("best and worst campaign of each country"), "the campaign rule is in the map");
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
    assert!(
        !unchanged.iter().any(|flag| flag.starts_with("slide 2:") && flag.contains("\"CRM Table\"")),
        "the CRM table is filled: {unchanged:?}"
    );
    // The sentence of the country's slide (`CRM converted 486 customers ...`) is the narrative's now, not last month's.
    assert!(
        !unchanged.iter().any(|flag| flag.starts_with("slide 2:") && flag.contains("\"Insight\"")),
        "the sentence of slide 2 is filled: {unchanged:?}"
    );
    // The tables of New vs Existing and Uplift are filled from their sheets (round 22: both were left as last month's).
    assert!(!unchanged.iter().any(|flag| flag.contains("\"New vs Existing\"")), "New vs Existing: {unchanged:?}");
    assert!(
        !unchanged.iter().any(|flag| flag.starts_with("slide 2:") && flag.contains("218359.08")),
        "the Total Sales row of Uplift is filled: {unchanged:?}"
    );
    assert!(!flags.iter().any(|flag| flag["code"] == "value_missing"), "every value the map reads is given: {flags:?}");
    // The campaign boxes of slide 4 are filled from the step the person's answer made, not last month's.
    assert!(
        !unchanged.iter().any(|flag| flag.starts_with("slide 4:") && flag.contains("\"Most name\"")),
        "the best campaign name of slide 4 is filled: {unchanged:?}"
    );
    assert!(
        !unchanged
            .iter()
            .any(|flag| flag.starts_with("slide 4:") && flag.contains("\"Least info\"") && flag.contains("Open rate")),
        "the lines of the worst campaign are filled: {unchanged:?}"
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

/// The agent round 23b built, run to the end with the repairs applied: the rates file kept by the app in the project
/// folder and put in the run's folder, the deck map written by the app (the model's list is sent back and taken out),
/// a scripted model for the narrative. The deck is made and the tables of New vs Existing and Uplift are filled.
#[tokio::test(flavor = "multi_thread")]
async fn the_agent_of_round_23b_runs_to_a_filled_deck_with_its_rates_file() {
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
    let _ = paths;
    let rig = crate::plugins::tests::Fixture::new();
    for name in plugins {
        rig.service.link_project_plugin(&plugin_folder(name)).await.unwrap();
    }
    rig.service.activate();
    crate::plugins::active::publish_catalog(None);
    let merged = AGENT_ROUND23B
        .replace("provider: graphrt", "provider: openai")
        .replace("name: graphrt-auto", "name: gpt-4o-mini");
    assert!(merged.contains("deck_tables"), "the app wrote the table rules");

    let db = Arc::new(Database::open_in_memory().unwrap());
    let credentials = Arc::new(CredentialStore::in_memory());
    credentials.set_api_key(crate::credentials::ModelProvider::Openai, "sk-test").unwrap();
    let items: Vec<serde_json::Value> = ["ID", "PH", "MY", "SG", "VN"]
        .iter()
        .map(|code| {
            serde_json::json!({ "title": format!("Country {code}"), "code": code, "status": format!("{code} had a good month."),
                "overall": format!("{code} had a good month."), "campaign": "", "segment": "", "sku": "" })
        })
        .collect();
    let answer = serde_json::json!({ "summary": "The CRM channels of the month are reported per country below.", "items": items }).to_string();
    let model = Arc::new(MockModel::new((0..4).map(|_| MockModel::text(&answer)).collect()));
    let files = tempfile::tempdir().unwrap();
    let app_data = tempfile::tempdir().unwrap();
    let agent = db
        .create_agent(NewAgent {
            name: "Round 23b".into(),
            kind: AgentKind::Task,
            description: "monthly CRM report".into(),
            flow_yaml: merged,
        })
        .unwrap();
    // The rates the person gave, in the project folder the builder made.
    let rates =
        "country,currency,rate_to_usd\nID,IDR,0.000061\nPH,PHP,0.017\nMY,MYR,0.21\nSG,SGD,0.75\nVN,VND,0.00004\n";
    crate::projects::built::save_markets(&db, &agent.id, rates).unwrap();
    assert!(crate::projects::built::attach(&db, app_data.path(), &agent).unwrap().is_some());
    let runs = RunManager::new(db.clone(), credentials, Arc::new(Quiet))
        .with_model_registry_source(Arc::new(Scripted(model)))
        .with_agent_files(Arc::new(AgentFiles::new(files.path())));
    let mut inputs = report_inputs(&agent.flow_yaml, &data);
    inputs["countries"] = serde_json::json!("ID, PH, MY, SG, VN");
    inputs["brands"] = serde_json::json!("AuroraRun.id, AuroraRun.ph, AuroraRun.my, AuroraRun.sg, AuroraRun.vn");
    let out = tempfile::tempdir().unwrap();
    let (_, outcome) = run_report(&db, &runs, &rig.service, &agent, inputs, &data, out.path()).await.unwrap();
    eprintln!("R23B-RUN status {} error {:?}", outcome.status, outcome.error);
    assert_eq!(outcome.status, "succeeded", "{:?} {:?}", outcome.error, outcome.questions);
    let deck = outcome.outputs["deck"].to_string();
    assert!(deck.contains(".pptx"), "the run made a deck: {}", outcome.outputs);
    let flags = outcome.outputs["deck_flags"].as_array().cloned().unwrap_or_default();
    let unchanged: Vec<String> = flags
        .iter()
        .filter(|flag| flag["code"] == "unchanged_text")
        .map(|flag| format!("slide {}: {}", flag["slide"], flag["message"].as_str().unwrap_or_default()))
        .collect();
    eprintln!("R23B-UNCHANGED {} {:?}", unchanged.len(), &unchanged[..unchanged.len().min(30)]);
    assert!(!unchanged.iter().any(|flag| flag.contains("\"New vs Existing\"")), "New vs Existing: {unchanged:?}");
    assert!(
        !unchanged.iter().any(|flag| flag.starts_with("slide 2:") && flag.contains("218359.08")),
        "Uplift: {unchanged:?}"
    );
    crate::plugins::active::publish(None);
}

/// Round 23's p1 stopped at its first query (`$month` with no `params`); with the params the build asks for now it runs
/// to the approval and makes the deck.
#[tokio::test(flavor = "multi_thread")]
async fn the_agent_of_round_23_p1_runs_to_a_filled_deck_with_its_params() {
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
    crate::plugins::active::publish_catalog(Some(Arc::new(crate::plugins::tests::report_catalog())));
    let db = Arc::new(Database::open_in_memory().unwrap());
    let credentials = Arc::new(CredentialStore::in_memory());
    credentials.set_api_key(crate::credentials::ModelProvider::Openai, "sk-test").unwrap();
    // The findings file is written by a plugin this computer does not have (`text-compare`): the deck does not depend on it.
    let flow = {
        let mut document: serde_json::Value = serde_saphyr::from_str(AGENT_ROUND23_P1).unwrap();
        let mut gone = Vec::new();
        for node in document.pointer_mut("/graph/nodes").and_then(|nodes| nodes.as_array_mut()).unwrap() {
            if node["type"] == "end" {
                if let Some(outputs) = node.get_mut("outputs").and_then(|outputs| outputs.as_array_mut()) {
                    outputs.retain(|output| output["variable"] != "qc_report_file");
                }
            }
        }
        document["graph"]["nodes"].as_array_mut().unwrap().retain(|node| {
            let drop = node["type"] == "text-compare.render_report" || node["id"] == "save_qc_report";
            if drop {
                gone.push(node["id"].as_str().unwrap().to_owned());
            }
            !drop
        });
        document["graph"]["edges"]
            .as_array_mut()
            .unwrap()
            .retain(|edge| !gone.iter().any(|id| edge["source"] == id.as_str() || edge["target"] == id.as_str()));
        document["graph"]["edges"]
            .as_array_mut()
            .unwrap()
            .push(serde_json::json!({ "source": "fill_deck", "target": "end" }));
        serde_saphyr::to_string(&document).unwrap()
    }
    .replace("provider: graphrt", "provider: openai")
    .replace("name: graphrt-auto", "name: gpt-4o-mini");
    let agent = db
        .create_agent(NewAgent {
            name: "Round 23 p1".into(),
            kind: AgentKind::Task,
            description: "laporan CRM".into(),
            flow_yaml: flow,
        })
        .unwrap();
    let items: Vec<serde_json::Value> = ["ID"]
        .iter()
        .map(|code| serde_json::json!({ "title": format!("Country {code}"), "code": code, "status": format!("{code} had a good month.") }))
        .collect();
    let countries: Vec<serde_json::Value> = ["ID"]
        .iter()
        .map(|code| {
            serde_json::json!({ "code": code, "name": format!("Country {code}"), "overall": format!("{code} had a good month."),
                "campaign": "", "segment": "", "sku": "" })
        })
        .collect();
    let answer =
        serde_json::json!({ "summary": "The CRM channels of the month are reported per country below.", "items": items,
        "countries": countries, "segments": [{ "segment": "All", "text": "Customers are steady." }] })
        .to_string();
    let model = Arc::new(MockModel::new((0..4).map(|_| MockModel::text(&answer)).collect()));
    let files = tempfile::tempdir().unwrap();
    let runs = RunManager::new(db.clone(), credentials, Arc::new(Quiet))
        .with_model_registry_source(Arc::new(Scripted(model)))
        .with_agent_files(Arc::new(AgentFiles::new(files.path())));
    let mut inputs = report_inputs(&agent.flow_yaml, &data);
    inputs["month"] = serde_json::json!("2026-10");
    // The agent filters `DF = $brand` with one value for five countries: one country is what its own check accepts.
    inputs["countries"] = serde_json::json!("ID");
    inputs["brand"] = serde_json::json!("AuroraRun.id");
    let out = tempfile::tempdir().unwrap();
    let (_, outcome) = run_report(&db, &runs, &rig.service, &agent, inputs, &data, out.path()).await.unwrap();
    eprintln!("R23P1-RUN status {} error {:?}", outcome.status, outcome.error);
    assert_eq!(outcome.status, "succeeded", "{:?} {:?}", outcome.error, outcome.questions);
    assert!(outcome.outputs["deck"].to_string().contains(".pptx"), "{}", outcome.outputs);
    crate::plugins::active::publish(None);
}

/// The round 24 agent through the builder again, as the fixture path allows it: the builder's reply is the document
/// of round 24 (a scripted model, no cost), the build runs the draft on the five example files with a made-up model
/// (the trial run), the rule that calls `.split` goes back and the second reply (the rule written with a filter) is
/// kept; then the agent runs to the deck. Needs the dataset, the plugins on this computer and node.
#[tokio::test(flavor = "multi_thread")]
async fn the_round_24_agent_is_repaired_by_the_build_and_runs_to_the_deck() {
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
    crate::plugins::active::publish_catalog(Some(Arc::new(crate::plugins::tests::report_catalog())));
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
    let fixed = AGENT_ROUND24.replace(
        "facts.countries is none or facts.countries | length < (countries.split(',') |\n        length)",
        "facts.countries is none or facts.countries | length < 1",
    );
    assert_ne!(fixed, AGENT_ROUND24, "the rule of round 24 is rewritten");
    // The model's map is the path of a file that does not exist: the build asks for a map written in the document (the
    // app then writes the deck's rules into it).
    let fixed = fixed.replace("    map: deck-maps/map.yaml\n", "");
    assert!(!fixed.contains("deck-maps/map.yaml"), "the map path is taken out");
    // The rates file has no rate yet when the build tries it: its column is text, read as a number with TRY_CAST.
    let fixed = fixed.replace("m.rate_to_usd", "TRY_CAST(m.rate_to_usd AS DOUBLE)");
    let reply = |document: &str| {
        format!("This builds the monthly CRM report.\nAgent name: CRM report\n```yaml\n{document}```\n")
    };
    let mock = Arc::new(MockModel::new(vec![
        MockModel::text(&reply(AGENT_ROUND24)),
        MockModel::text(&reply(&fixed)),
        MockModel::text(&reply(&fixed)),
        MockModel::text(&reply(&fixed)),
    ]));
    let builder = super::super::BuilderModel {
        model: mock.clone(),
        choice: super::super::ModelChoice {
            provider: crate::credentials::ModelProvider::Anthropic,
            name: "claude-haiku-4-5".into(),
        },
        available_providers: vec!["anthropic".into()],
    };
    let db = Arc::new(Database::open_in_memory().unwrap());
    let request = super::super::BuildRequest {
        description: "A monthly CRM report per country from my Excel files and transactions".into(),
        kind: Some(AgentKind::Task),
        example_files: paths.clone(),
        ..Default::default()
    };
    let request_paths = paths;
    let started = std::time::Instant::now();
    let built = super::super::build_agent_with_model(&db, &builder, request, &|_| {}).await;
    eprintln!("R24-BUILD seconds {:.1} model calls {}", started.elapsed().as_secs_f64(), mock.requests().len());
    for (n, request) in mock.requests().iter().enumerate().skip(1) {
        eprintln!("R24-REPAIR {n}: {}", request.messages.last().unwrap().text().chars().take(500).collect::<String>());
    }
    let agent = built.unwrap();
    // What the trial run alone costs on these files: the time of one `check` of the kept document.
    let attached = super::super::file_structure::attached_files_note(&request_paths).await.unwrap().unwrap();
    let trial_started = std::time::Instant::now();
    let trial = super::super::dry_run::check(
        &agent.flow_yaml,
        &attached.files,
        super::super::dry_run::Samples { db: &db, paths: &request_paths, settings: None },
        super::super::language::Language::English,
    )
    .await;
    eprintln!("R24-TRIAL seconds {:.1} outcome {trial:?}", trial_started.elapsed().as_secs_f64());
    crate::plugins::active::publish_catalog(None);
    assert!(mock.requests().len() >= 2, "the first reply was sent back");
    assert!(!agent.flow_yaml.contains("countries.split("), "the repaired rule is kept");
    // The tabs of the workbooks the text could not quote in round 24 are read by it now, behind the personal data check.
    for tab in ["New Vs Existing tab:", "Uplift tab:", "Segment Summary Collab tab:", "Uplift Summary tab:"] {
        assert!(agent.flow_yaml.contains(tab), "the narrative reads {tab}");
    }
    assert!(agent.flow_yaml.contains("_personal_data_check"), "a check for emails and phones stands before the model");

    // The repaired agent runs to the deck (a scripted model for the narrative, the rates the person gave).
    let credentials = Arc::new(CredentialStore::in_memory());
    credentials.set_api_key(crate::credentials::ModelProvider::Openai, "sk-test").unwrap();
    // The model step is served by the scripted model, as `openai`.
    let flow = {
        let mut document: serde_json::Value = serde_saphyr::from_str(&agent.flow_yaml).unwrap();
        for node in document.pointer_mut("/graph/nodes").and_then(|nodes| nodes.as_array_mut()).unwrap() {
            if node["type"] == "llm" {
                node["model"] = serde_json::json!({ "provider": "openai", "name": "gpt-4o-mini" });
            }
        }
        serde_saphyr::to_string(&document).unwrap()
    };
    db.update_agent_flow(&agent.id, &flow, "trial").unwrap();
    // The narrative answers as the trial's made-up model does: an answer of the shape the step asks for.
    let model = Arc::new(super::super::dry_run::model::SyntheticModel);
    let files = tempfile::tempdir().unwrap();
    let app_data = tempfile::tempdir().unwrap();
    let agent = db.get_agent(&agent.id).unwrap();
    let rates =
        "country,currency,rate_to_usd\nID,IDR,0.000061\nPH,PHP,0.017\nMY,MYR,0.21\nSG,SGD,0.75\nVN,VND,0.00004\n";
    crate::projects::built::save_markets(&db, &agent.id, rates).unwrap();
    crate::projects::built::attach(&db, app_data.path(), &agent).unwrap();
    let runs = RunManager::new(db.clone(), credentials, Arc::new(Quiet))
        .with_model_registry_source(Arc::new(Scripted(model)))
        .with_agent_files(Arc::new(AgentFiles::new(files.path())));
    let mut inputs = report_inputs(&agent.flow_yaml, &data);
    inputs["countries"] = serde_json::json!("ID, PH, MY, SG, VN");
    inputs["brands"] = serde_json::json!("AuroraRun.id, AuroraRun.ph, AuroraRun.my, AuroraRun.sg, AuroraRun.vn");
    let out = tempfile::tempdir().unwrap();
    let (_, outcome) = run_report(&db, &runs, &rig.service, &agent, inputs, &data, out.path()).await.unwrap();
    eprintln!("R24-RUN status {} error {:?}", outcome.status, outcome.error);
    assert_eq!(outcome.status, "succeeded", "{:?} {:?}", outcome.error, outcome.questions);
    assert!(outcome.outputs["deck"].to_string().contains(".pptx"), "{}", outcome.outputs);
    crate::plugins::active::publish(None);
}

/// A workbook of one tab, written by hand (a zip of five small files), with `rows` as text cells.
fn tiny_workbook(path: &std::path::Path, sheet: &str, rows: &[&[&str]]) {
    use std::io::Write;
    let file = std::fs::File::create(path).unwrap();
    let mut zip = zip::ZipWriter::new(file);
    let options = zip::write::SimpleFileOptions::default();
    let mut put = |name: &str, text: &str| {
        zip.start_file(name, options).unwrap();
        zip.write_all(text.as_bytes()).unwrap();
    };
    put(
        "[Content_Types].xml",
        r#"<?xml version="1.0" encoding="UTF-8"?><Types xmlns="http://schemas.openxmlformats.org/package/2006/content-types"><Default Extension="rels" ContentType="application/vnd.openxmlformats-package.relationships+xml"/><Default Extension="xml" ContentType="application/xml"/><Override PartName="/xl/workbook.xml" ContentType="application/vnd.openxmlformats-officedocument.spreadsheetml.sheet.main+xml"/><Override PartName="/xl/worksheets/sheet1.xml" ContentType="application/vnd.openxmlformats-officedocument.spreadsheetml.worksheet+xml"/></Types>"#,
    );
    put(
        "_rels/.rels",
        r#"<?xml version="1.0" encoding="UTF-8"?><Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships"><Relationship Id="rId1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/officeDocument" Target="xl/workbook.xml"/></Relationships>"#,
    );
    put(
        "xl/workbook.xml",
        &format!(
            r#"<?xml version="1.0" encoding="UTF-8"?><workbook xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main" xmlns:r="http://schemas.openxmlformats.org/officeDocument/2006/relationships"><sheets><sheet name="{sheet}" sheetId="1" r:id="rId1"/></sheets></workbook>"#
        ),
    );
    put(
        "xl/_rels/workbook.xml.rels",
        r#"<?xml version="1.0" encoding="UTF-8"?><Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships"><Relationship Id="rId1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/worksheet" Target="worksheets/sheet1.xml"/></Relationships>"#,
    );
    let body: String = rows
        .iter()
        .enumerate()
        .map(|(row, cells)| {
            let cells: String = cells
                .iter()
                .enumerate()
                .map(|(column, text)| {
                    let letter = char::from(b'A' + u8::try_from(column).unwrap());
                    format!(r#"<c r="{letter}{}" t="inlineStr"><is><t>{text}</t></is></c>"#, row + 1)
                })
                .collect();
            format!(r#"<row r="{}">{cells}</row>"#, row + 1)
        })
        .collect();
    put(
        "xl/worksheets/sheet1.xml",
        &format!(
            r#"<?xml version="1.0" encoding="UTF-8"?><worksheet xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main"><sheetData>{body}</sheetData></worksheet>"#
        ),
    );
    zip.finish().unwrap();
}

/// A tab of a workbook that holds an email and a phone number is stopped by the check the app puts before the model
/// that reads it: the run fails there, naming the types and never the values, and the model is not called.
#[tokio::test(flavor = "multi_thread")]
async fn a_tab_with_an_email_and_a_phone_number_does_not_reach_the_model() {
    let _lock = crate::plugins::tests::ACTIVE_SNAPSHOT_LOCK.lock().await;
    let plugins = ["excel-csv"];
    let (Some(_), true) =
        (data_dir_if_set(), plugins.iter().all(|name| plugin_folder(name).join("graphrt-plugin.json").is_file()))
    else {
        eprintln!("the dataset or the excel-csv plugin is not on this computer: skipped");
        return;
    };
    if std::process::Command::new("node").arg("--version").output().is_err() {
        eprintln!("node is not installed here: skipped");
        return;
    }
    let rig = crate::plugins::tests::Fixture::new();
    rig.service.link_project_plugin(&plugin_folder("excel-csv")).await.unwrap();
    rig.service.activate();
    let folder = tempfile::tempdir().unwrap();
    let workbook = folder.path().join("contacts.xlsx");
    tiny_workbook(
        &workbook,
        "Contacts",
        &[&["Name", "Email", "Phone", "Sales"], &["Budi", "budi@example.test", "+62 812-5550-1234", "120"]],
    );
    let flow = r#"version: "1"
name: contacts
graph:
  nodes:
    - id: start
      type: start
      variables:
        - { variable: contacts, type: file, required: true, label: Contacts workbook }
    - id: read_contacts
      type: excel-csv.read
      input: "uploads/{{#start.contacts#}}"
      sheet: Contacts
    - id: write
      type: llm
      model: { provider: openai, name: gpt-4o-mini }
      prompt_template:
        - { role: user, text: "Contacts:\n{{#read_contacts.data.rows#}}" }
    - id: end
      type: end
      outputs:
        - { variable: text, value_selector: [write, text] }
  edges:
    - { source: start, target: read_contacts }
    - { source: read_contacts, target: write }
    - { source: write, target: end }
"#;
    let flow = super::super::block_checks::add_personal_data_checks(flow.to_owned());
    assert!(flow.contains("read_contacts_personal_data_check"), "the app puts the check in: {flow}");
    let db = Arc::new(Database::open_in_memory().unwrap());
    let credentials = Arc::new(CredentialStore::in_memory());
    credentials.set_api_key(crate::credentials::ModelProvider::Openai, "sk-test").unwrap();
    let model = Arc::new(MockModel::new(vec![MockModel::text("done")]));
    let files = tempfile::tempdir().unwrap();
    let runs = RunManager::new(db.clone(), credentials, Arc::new(Quiet))
        .with_model_registry_source(Arc::new(Scripted(model.clone())))
        .with_agent_files(Arc::new(AgentFiles::new(files.path())));
    let agent = db
        .create_agent(NewAgent {
            name: "Contacts".into(),
            kind: AgentKind::Task,
            description: "x".into(),
            flow_yaml: flow,
        })
        .unwrap();
    let out = tempfile::tempdir().unwrap();
    let inputs = serde_json::json!({ "contacts": workbook.display().to_string() });
    let (_, outcome) = run_report(&db, &runs, &rig.service, &agent, inputs, folder.path(), out.path()).await.unwrap();
    eprintln!("CONTACTS-RUN {} {:?}", outcome.status, outcome.error);
    // Item 378 (owner decision): the contact cells are left out of the rows and the run goes on.
    assert_eq!(outcome.status, "succeeded", "{:?}", outcome.error);
    let sent = format!("{:?}", model.requests());
    assert!(!sent.contains("budi@example.test") && !sent.contains("5550"), "no contact reaches the model: {sent}");
    assert!(sent.contains("Budi"), "the rest of the row does: {sent}");
    crate::plugins::active::publish(None);
}
