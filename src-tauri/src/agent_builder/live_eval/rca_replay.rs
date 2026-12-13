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
