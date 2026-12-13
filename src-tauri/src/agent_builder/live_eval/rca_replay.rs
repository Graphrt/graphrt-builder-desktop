//! Item 378's root-cause proposals (`docs/rounds/item378/RCA-*.md`), measured with no model: the replies a paid round
//! recorded (`<round>/raw/<uc>/call-NN-reply.txt`) go through the app's own draft loop one after the other, as the
//! model's answers, and the loop's requests are what the app would have sent.
//!
//! What it measures per case: how many model calls the loop asks until it has a valid draft (or the recorded replies
//! end), the repair messages it sends, and how many findings each message carries. The recorded replies were answers to
//! the old repair messages, so a loop that mends more itself or sends more findings at once reaches a valid draft in
//! fewer of them; what the model would have written to a longer message is not replayed (a paid round shows that).
//!
//! `GRAPHRT_RCA_ROUND=~/.cache/graphrt-rounds/round-item378-rerun6 GRAPHRT_UC_DATA=<folder of make_use_cases.py>
//!  GRAPHRT_RCA_OUT=<json> cargo test --lib agent_builder::live_eval::rca_replay -- --ignored --nocapture`
//! Needs the network to the plugin catalog (the prompts and the checks read its steps). `GRAPHRT_RCA_ONLY=uc03,uc04`
//! picks cases.

use std::path::{Path, PathBuf};
use std::sync::Arc;

use graphrt_llm::mock::MockModel;
use serde_json::json;

use super::report::{plugin_service, shellexpand_home, APP_DATA};
use crate::agent_builder::{build_agent_in, BuildRequest, BuilderModel};
use crate::credentials::{CredentialStore, ModelChoice, ModelProvider};
use crate::storage::Database;

const CASES: &str = include_str!("../../../fixtures/use-cases/use-cases.json");

/// The text of the last message of a recorded request.
fn last_user_text(call: &serde_json::Value) -> String {
    let content = &call["messages"].as_array().and_then(|messages| messages.last()).map(|m| m["content"].clone());
    match content {
        Some(serde_json::Value::String(text)) => text.clone(),
        Some(serde_json::Value::Array(blocks)) => {
            blocks.iter().filter_map(|block| block["text"].as_str()).collect::<Vec<_>>().join("\n")
        }
        _ => String::new(),
    }
}

/// A request of the repair rounds of one build (not its first call, not the checks after the build).
fn is_repair_request(text: &str) -> bool {
    text.starts_with("graphrt could not use that document")
        || text.starts_with("The document you sent is not fixed")
        || text.starts_with("The patch in that reply could not be read")
        || text.starts_with("That reply had no workflow document")
}

/// The replies of the first build of a recorded case: the draft and each repair round after it.
fn recorded_replies(case_dir: &Path) -> Vec<String> {
    let mut replies = Vec::new();
    for number in 1.. {
        let call = case_dir.join(format!("call-{number:02}.json"));
        let reply = case_dir.join(format!("call-{number:02}-reply.txt"));
        let (Ok(request), Ok(text)) = (std::fs::read_to_string(&call), std::fs::read_to_string(&reply)) else { break };
        let request: serde_json::Value = serde_json::from_str(&request).unwrap_or_default();
        if number > 1 && !is_repair_request(&last_user_text(&request)) {
            break;
        }
        replies.push(text);
    }
    replies
}

/// What the loop said to the model in a repair round: the last message of its request.
fn repair_texts(mock: &MockModel) -> Vec<String> {
    mock.requests()
        .iter()
        .skip(1)
        .map(|request| request.messages.last().map(graphrt_llm::Message::text).unwrap_or_default())
        .collect()
}

fn files_of(case: &serde_json::Value, key: &str, root: &Path) -> Vec<String> {
    case[key]
        .as_array()
        .map(|list| {
            list.iter().filter_map(|name| name.as_str()).map(|name| root.join(name).display().to_string()).collect()
        })
        .unwrap_or_default()
}

#[tokio::test(flavor = "multi_thread")]
#[ignore = "needs the recorded round, its example files and the network to the plugin catalog; no model"]
async fn rca_replay() {
    let round = PathBuf::from(shellexpand_home(&std::env::var("GRAPHRT_RCA_ROUND").expect("GRAPHRT_RCA_ROUND")));
    let data = PathBuf::from(shellexpand_home(&std::env::var("GRAPHRT_UC_DATA").expect("GRAPHRT_UC_DATA")));
    let only: Vec<String> = std::env::var("GRAPHRT_RCA_ONLY")
        .map(|list| list.split(',').map(|item| item.trim().to_owned()).collect())
        .unwrap_or_default();
    let cases: serde_json::Value = serde_json::from_str(CASES).expect("use-cases.json");
    let credentials = Arc::new(CredentialStore::in_memory());
    let app_data = tempfile::tempdir().unwrap();
    let _ = APP_DATA.set(app_data.path().to_path_buf());
    let _plugins = plugin_service(app_data.path(), credentials.clone()).await;
    for kind in ["excel-csv.write", "postgres.query", "slack.api_request"] {
        println!("RCA catalog: `{kind}` has a schema: {}", crate::plugins::catalog_config_schema(kind).is_some());
    }
    let mut results = Vec::new();
    for case in cases.as_array().expect("cases") {
        let id = case["id"].as_str().unwrap_or_default();
        if !only.is_empty() && !only.iter().any(|item| item == id) {
            continue;
        }
        let replies = recorded_replies(&round.join("raw").join(id));
        if replies.is_empty() {
            continue;
        }
        let mock = Arc::new(MockModel::new(replies.iter().map(|reply| MockModel::text(reply)).collect()));
        let builder = BuilderModel {
            model: mock.clone(),
            choice: ModelChoice { provider: ModelProvider::Anthropic, name: "claude-haiku-4-5".into() },
            available_providers: vec!["graphrt".into(), "openai".into(), "anthropic".into()],
        };
        let db = Database::open_in_memory().unwrap();
        let request = BuildRequest {
            description: case["turns"][0].as_str().unwrap_or_default().to_owned(),
            kind: (case["kind"] == "chatbot").then_some(crate::storage::models::AgentKind::Chatbot),
            example_files: files_of(case, "example_files", &data),
            context_files: files_of(case, "context_files", &data),
            expected_files: files_of(case, "expected_files", &data),
            ..Default::default()
        };
        let outcome =
            build_agent_in(&db, &builder.in_new_conversation(), request, &|_| {}, Some(app_data.path())).await;
        let sent = repair_texts(&mock);
        let (end, detail) = match &outcome {
            Ok(_) => ("valid", String::new()),
            Err(crate::error::AppError::DraftNotValid { problem, .. }) => ("not-valid", problem.clone()),
            Err(error) => ("stopped", error.to_string()),
        };
        println!(
            "RCA {id}: recorded replies {}, model calls asked {}, repair messages {}, end {end}",
            replies.len(),
            mock.requests().len(),
            sent.len()
        );
        for (index, text) in sent.iter().enumerate() {
            println!("RCA   repair {}: {}", index + 1, text.chars().take(160).collect::<String>().replace('\n', " "));
        }
        results.push(json!({
            "case": id,
            "recorded_replies": replies.len(),
            "model_calls_asked": mock.requests().len(),
            "repair_messages": sent,
            "end": end,
            "detail": detail.chars().take(400).collect::<String>(),
        }));
    }
    if let Ok(out) = std::env::var("GRAPHRT_RCA_OUT") {
        std::fs::write(shellexpand_home(&out), serde_json::to_string_pretty(&results).unwrap()).unwrap();
    }
}

/// Item 378's proposal 3 on the final agents of a recorded round: the addresses, channels and phone numbers still written
/// into plugin steps before and after the app's move to `config/settings.csv` (`settings_table`). No model.
/// `GRAPHRT_RCA_ROUND=<round> cargo test --lib agent_builder::live_eval::rca_replay::rca_literals -- --ignored --nocapture`
#[tokio::test(flavor = "multi_thread")]
#[ignore = "needs the recorded round and the network to the plugin catalog; no model"]
async fn rca_literals() {
    let round = PathBuf::from(shellexpand_home(&std::env::var("GRAPHRT_RCA_ROUND").expect("GRAPHRT_RCA_ROUND")));
    let credentials = Arc::new(CredentialStore::in_memory());
    let app_data = tempfile::tempdir().unwrap();
    let _ = APP_DATA.set(app_data.path().to_path_buf());
    let _plugins = plugin_service(app_data.path(), credentials).await;
    let cases: serde_json::Value = serde_json::from_str(CASES).expect("use-cases.json");
    let (mut before_total, mut after_total) = (0, 0);
    let (mut titles_before, mut titles_after) = (0, 0);
    for case in cases.as_array().expect("cases") {
        let id = case["id"].as_str().unwrap_or_default();
        let path = round.join("raw").join(id).join("graphrt-auto").join(format!("{id}-a1")).join("flow.yaml");
        let Ok(flow) = std::fs::read_to_string(&path) else { continue };
        let request = case["turns"]
            .as_array()
            .map(|turns| turns.iter().filter_map(|t| t.as_str()).collect::<Vec<_>>().join("\n"));
        let before = crate::agent_builder::settings_table::literal_addresses(&flow);
        let moved = crate::agent_builder::settings_table::move_to_table(&flow, &request.unwrap_or_default());
        let after = moved
            .as_ref()
            .map_or(before, |moved| crate::agent_builder::settings_table::literal_addresses(&moved.flow_yaml));
        if let (Ok(out), Some(moved)) = (std::env::var("GRAPHRT_RCA_OUT"), moved.as_ref()) {
            let folder = PathBuf::from(shellexpand_home(&out));
            let _ = std::fs::create_dir_all(&folder);
            let _ = std::fs::write(folder.join(format!("{id}-after.yaml")), &moved.flow_yaml);
            let _ = std::fs::write(folder.join(format!("{id}-settings.csv")), &moved.csv);
        }
        let rows = moved.map_or(0, |moved| moved.settings.len());
        let language = if case["language"] == "id" {
            crate::agent_builder::language::Language::Indonesian
        } else {
            crate::agent_builder::language::Language::English
        };
        let english_before = crate::agent_builder::app_texts::english_app_titles(&flow);
        let localized = crate::agent_builder::app_texts::localize_app_titles(flow.clone(), language);
        let english_after = if language == crate::agent_builder::language::Language::Indonesian {
            crate::agent_builder::app_texts::english_app_titles(&localized)
        } else {
            english_before
        };
        println!(
            "RCA3 {id} ({}): literal addresses before {before}, after {after}, rows made {rows}; English titles of app steps before {english_before}, after {english_after}",
            case["language"].as_str().unwrap_or("?")
        );
        before_total += before;
        after_total += after;
        if language == crate::agent_builder::language::Language::Indonesian {
            titles_before += english_before;
            titles_after += english_after;
        }
    }
    println!("RCA3 total: literal addresses before {before_total}, after {after_total}; English app titles in Indonesian agents before {titles_before}, after {titles_after}");
}

/// Item 378's proposal 2 on the final agents of a recorded round: what the trial run (`dry_run::check`) does with each
/// of them on its example files, and which opening sentences of the first reply (`call-01-reply.txt`) say what no step of
/// the final document does (`claims`). No model; the plugins the trial needs are installed from the catalog as the
/// app does. `GRAPHRT_RCA_ROUND=<round> GRAPHRT_UC_DATA=<folder> cargo test --lib
/// agent_builder::live_eval::rca_replay::rca_trial -- --ignored --nocapture`
#[tokio::test(flavor = "multi_thread")]
#[ignore = "needs the recorded round, its example files, node and the network to the plugin catalog; no model"]
async fn rca_trial() {
    use crate::agent_builder::language::Language;
    let round = PathBuf::from(shellexpand_home(&std::env::var("GRAPHRT_RCA_ROUND").expect("GRAPHRT_RCA_ROUND")));
    let data = PathBuf::from(shellexpand_home(&std::env::var("GRAPHRT_UC_DATA").expect("GRAPHRT_UC_DATA")));
    let credentials = Arc::new(CredentialStore::in_memory());
    let app_data = tempfile::tempdir().unwrap();
    let _ = APP_DATA.set(app_data.path().to_path_buf());
    let _plugins = plugin_service(app_data.path(), credentials).await;
    let cases: serde_json::Value = serde_json::from_str(CASES).expect("use-cases.json");
    let db = Database::open_in_memory().unwrap();
    let (mut ran, mut cases_seen, mut claimed) = (0, 0, 0);
    for case in cases.as_array().expect("cases") {
        let id = case["id"].as_str().unwrap_or_default();
        let case_dir = round.join("raw").join(id);
        let flow_path = case_dir.join("graphrt-auto").join(format!("{id}-a1")).join("flow.yaml");
        let Ok(flow) = std::fs::read_to_string(&flow_path) else { continue };
        cases_seen += 1;
        let paths = files_of(case, "example_files", &data);
        let files = match crate::agent_builder::file_structure::attached_files_note(&paths).await {
            Ok(Some(attached)) => attached.files,
            _ => Vec::new(),
        };
        let language = if case["language"] == "id" { Language::Indonesian } else { Language::English };
        let settings = crate::agent_builder::settings_table::skeleton(&flow);
        let outcome = crate::agent_builder::dry_run::check(
            &flow,
            &files,
            crate::agent_builder::dry_run::Samples { db: &db, paths: &paths, settings: settings.as_deref() },
            language,
        )
        .await;
        let record = crate::agent_builder::dry_run::take_records(&paths).pop();
        let status = record.as_ref().map_or("none", |record| record.status);
        let reason =
            record.as_ref().map(|record| record.reason.chars().take(110).collect::<String>()).unwrap_or_default();
        if status == "ran" || status == "found a problem" {
            ran += 1;
        }
        let first = std::fs::read_to_string(case_dir.join("call-01-reply.txt")).unwrap_or_default();
        let opening = crate::agent_builder::live::opening_text(&first);
        let claim = crate::agent_builder::claims::unbacked_claim(&opening, &flow, language);
        if claim.is_some() {
            claimed += 1;
        }
        println!(
            "RCA2 {id}: trial {status}{}; unbacked claim in the first reply: {}",
            if reason.is_empty() { String::new() } else { format!(" [{reason}]") },
            claim.is_some()
        );
        let _ = outcome;
    }
    println!("RCA2 total: cases {cases_seen}, trial ran {ran}, claims without a step {claimed}");
}

/// The settings table a recorded run kept (`workspace/agent-files/<id>/config/settings.csv`).
fn recorded_settings(case_dir: &Path, id: &str) -> Option<String> {
    let agent_files = case_dir.join("graphrt-auto").join(format!("{id}-a1")).join("workspace").join("agent-files");
    std::fs::read_dir(agent_files)
        .ok()?
        .filter_map(Result::ok)
        .find_map(|entry| std::fs::read_to_string(entry.path().join("config").join("settings.csv")).ok())
}

/// Item 378's proposal 3 on the final agents of a recorded round: which saved agents read a file the saved agent would not
/// have at its first run. "Before": the document reads `config/settings.csv` and the run's workspace had no such file (the
/// run stops with `not_found`). "Caught": the end-of-build check ([`crate::agent_builder::config_files::problem`]) sends
/// the document back, given the table the build makes for it. No model.
/// `GRAPHRT_RCA_ROUND=<round> cargo test --lib agent_builder::live_eval::rca_replay::rca_config_files -- --ignored --nocapture`
#[test]
#[ignore = "needs the recorded round; no model"]
fn rca_config_files() {
    let round = PathBuf::from(shellexpand_home(&std::env::var("GRAPHRT_RCA_ROUND").expect("GRAPHRT_RCA_ROUND")));
    let cases: serde_json::Value = serde_json::from_str(CASES).expect("use-cases.json");
    let (mut without_file, mut caught, mut seen) = (0, 0, 0);
    for case in cases.as_array().expect("cases") {
        let id = case["id"].as_str().unwrap_or_default();
        let case_dir = round.join("raw").join(id);
        let flow_path = case_dir.join("graphrt-auto").join(format!("{id}-a1")).join("flow.yaml");
        let Ok(flow) = std::fs::read_to_string(&flow_path) else { continue };
        if !crate::agent_builder::settings_table::reads_file(&flow) {
            continue;
        }
        seen += 1;
        let had_file = recorded_settings(&case_dir, id).is_some();
        let table = crate::agent_builder::settings_table::completed(&flow, None);
        let flagged = crate::agent_builder::config_files::problem(&flow, table.as_deref());
        without_file += usize::from(!had_file);
        caught += usize::from(flagged.is_some());
        println!(
            "RCA3 {id}: reads config/settings.csv; the run's workspace had it: {had_file}; the build makes rows for it: {}; the end-of-build check sends it back: {}",
            table.is_some(),
            flagged.is_some()
        );
    }
    println!(
        "RCA3 files total: agents that read config/settings.csv {seen}, run without the file {without_file}, sent back by the check {caught}"
    );
}
