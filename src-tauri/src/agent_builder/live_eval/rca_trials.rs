//! Item 378's run-fail proposal 2 (the trial runs what it can run, and a stop is not "ran"), measured on the saved agents of
//! recorded rounds with no model: the trial run (`dry_run::check`: the engine, a made-up model, the plugins installed from
//! the catalog) on each saved `flow.yaml` and its example files, with the settings table the recorded run kept.
//! See `docs/rounds/run-fail/`.
//!
//! `GRAPHRT_RCA_ROUND=<round> GRAPHRT_UC_DATA=<folder> cargo test --lib agent_builder::live_eval::rca_trials -- --ignored --nocapture`

use std::path::{Path, PathBuf};
use std::sync::Arc;

use super::report::{plugin_service, shellexpand_home, APP_DATA};
use crate::agent_builder::language::Language;
use crate::credentials::CredentialStore;
use crate::storage::Database;

const CASES: &str = include_str!("../../../fixtures/use-cases/use-cases.json");

fn files_of(case: &serde_json::Value, key: &str, root: &Path) -> Vec<String> {
    case[key]
        .as_array()
        .map(|list| {
            list.iter().filter_map(|name| name.as_str()).map(|name| root.join(name).display().to_string()).collect()
        })
        .unwrap_or_default()
}

/// The settings table a recorded run kept (`workspace/agent-files/<id>/config/settings.csv`).
fn settings_of_the_recorded_run(case_dir: &Path, id: &str) -> Option<String> {
    let agent_files = case_dir.join("graphrt-auto").join(format!("{id}-a1")).join("workspace").join("agent-files");
    std::fs::read_dir(agent_files)
        .ok()?
        .filter_map(Result::ok)
        .find_map(|entry| std::fs::read_to_string(entry.path().join("config").join("settings.csv")).ok())
}

#[tokio::test(flavor = "multi_thread")]
#[ignore = "needs the recorded round, its example files, node and the network to the plugin catalog; no model"]
async fn rca_trials() {
    let round = PathBuf::from(shellexpand_home(&std::env::var("GRAPHRT_RCA_ROUND").expect("GRAPHRT_RCA_ROUND")));
    let data = PathBuf::from(shellexpand_home(&std::env::var("GRAPHRT_UC_DATA").expect("GRAPHRT_UC_DATA")));
    let credentials = Arc::new(CredentialStore::in_memory());
    let app_data = tempfile::tempdir().unwrap();
    let _ = APP_DATA.set(app_data.path().to_path_buf());
    let _plugins = plugin_service(app_data.path(), credentials).await;
    let cases: serde_json::Value = serde_json::from_str(CASES).expect("use-cases.json");
    let db = Database::open_in_memory().unwrap();
    let mut counts: std::collections::BTreeMap<String, usize> = std::collections::BTreeMap::new();
    for case in cases.as_array().expect("cases") {
        let id = case["id"].as_str().unwrap_or_default();
        let case_dir = round.join("raw").join(id);
        let flow_path = case_dir.join("graphrt-auto").join(format!("{id}-a1")).join("flow.yaml");
        let Ok(flow) = std::fs::read_to_string(&flow_path) else { continue };
        let paths = files_of(case, "example_files", &data);
        let files = match crate::agent_builder::file_structure::attached_files_note(&paths).await {
            Ok(Some(attached)) => attached.files,
            _ => Vec::new(),
        };
        let language = if case["language"] == "id" { Language::Indonesian } else { Language::English };
        let settings = settings_of_the_recorded_run(&case_dir, id)
            .or_else(|| crate::agent_builder::settings_table::skeleton(&flow));
        crate::agent_builder::dry_run::check(
            &flow,
            &files,
            crate::agent_builder::dry_run::Samples { db: &db, paths: &paths, settings: settings.as_deref() },
            language,
        )
        .await;
        let record = crate::agent_builder::dry_run::take_records(&paths).pop();
        let status = record.as_ref().map_or("none", |record| record.status);
        let reason =
            record.as_ref().map(|record| record.reason.chars().take(150).collect::<String>()).unwrap_or_default();
        *counts.entry(status.to_owned()).or_default() += 1;
        println!("RCA2 {id}: trial {status}{}", if reason.is_empty() { String::new() } else { format!(" [{reason}]") });
    }
    println!(
        "RCA2 total: {}",
        counts.iter().map(|(status, count)| format!("{status} {count}")).collect::<Vec<_>>().join(", ")
    );
}
