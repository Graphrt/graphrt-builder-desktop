//! Item 378's run-fail measure fixes (the harness of the rounds), measured on the saved agents of recorded rounds with no
//! model: the inputs the harness gives a case, and the fields of an approval form it leaves empty. See `docs/rounds/run-fail/`.
//!
//! `GRAPHRT_RCA_ROUND=<round> cargo test --lib agent_builder::live_eval::rca_harness -- --ignored --nocapture`

use std::path::PathBuf;
use std::sync::Arc;

use super::report::{plugin_service, shellexpand_home, APP_DATA};
use crate::credentials::CredentialStore;

const CASES: &str = include_str!("../../../fixtures/use-cases/use-cases.json");

#[tokio::test(flavor = "multi_thread")]
#[ignore = "needs the recorded round and the network to the plugin catalog; no model"]
async fn rca_harness() {
    let round = PathBuf::from(shellexpand_home(&std::env::var("GRAPHRT_RCA_ROUND").expect("GRAPHRT_RCA_ROUND")));
    let credentials = Arc::new(CredentialStore::in_memory());
    let app_data = tempfile::tempdir().unwrap();
    let _ = APP_DATA.set(app_data.path().to_path_buf());
    let _plugins = plugin_service(app_data.path(), credentials).await;
    let cases: serde_json::Value = serde_json::from_str(CASES).expect("use-cases.json");
    let (mut with_values, mut value_used_before, mut value_used_after) = (0, 0, 0);
    let (mut required_before, mut required_after) = (0, 0);
    let mut contradicted = 0;
    for case in cases.as_array().expect("cases") {
        let id = case["id"].as_str().unwrap_or_default();
        let dir = round.join("raw").join(id).join("graphrt-auto").join(format!("{id}-a1"));
        let Ok(flow) = std::fs::read_to_string(dir.join("flow.yaml")) else { continue };
        // The inputs: does the value of the case reach the agent?
        let values = case["run"]["values"].as_object().cloned().unwrap_or_default();
        if !values.is_empty() {
            let recorded: serde_json::Value =
                serde_json::from_str(&std::fs::read_to_string(dir.join("inputs.json")).unwrap_or_default())
                    .unwrap_or_default();
            let now = super::advanced::case_inputs(&flow, case);
            let reached = |inputs: &serde_json::Value| {
                values
                    .values()
                    .filter(|value| inputs.as_object().is_some_and(|map| map.values().any(|given| given == *value)))
                    .count()
            };
            with_values += values.len();
            value_used_before += reached(&recorded);
            value_used_after += reached(&now);
            println!(
                "RCA4 {id}: values of the case {}, reached the agent before {}, after {}",
                values.len(),
                reached(&recorded),
                reached(&now)
            );
        }
        // The check says no file was written; the folder of the saved run says otherwise.
        let summary = std::fs::read_to_string(dir.join("brief-check.json"))
            .ok()
            .and_then(|text| serde_json::from_str::<serde_json::Value>(&text).ok())
            .and_then(|check| check["summary"].as_str().map(str::to_owned))
            .unwrap_or_default();
        let written = super::report_files::files_below(&dir.join("workspace"));
        for claim in super::report_files::contradicted_file_claims(&summary, &written) {
            contradicted += 1;
            println!("RCA4 {id}: {claim}");
        }
        // The approval forms: required fields with no default, which an empty answer leaves empty.
        let Ok(document) = serde_saphyr::from_str::<serde_json::Value>(&flow) else { continue };
        let nodes = document.pointer("/graph/nodes").and_then(|nodes| nodes.as_array()).cloned().unwrap_or_default();
        for node in nodes.iter().filter(|node| node["type"] == "human-input") {
            let fields: Vec<(String, String, String, bool, serde_json::Value)> = node
                .pointer("/form/fields")
                .and_then(|fields| fields.as_array())
                .map(|fields| {
                    fields
                        .iter()
                        .map(|field| {
                            (
                                field["name"].as_str().unwrap_or_default().to_owned(),
                                field["label"].as_str().unwrap_or_default().to_owned(),
                                field["type"].as_str().unwrap_or("text").to_owned(),
                                field["required"].as_bool().unwrap_or(false),
                                field.get("default").cloned().unwrap_or(serde_json::Value::Null),
                            )
                        })
                        .collect()
                })
                .unwrap_or_default();
            let blank = |default: &serde_json::Value| default.is_null() || default == &serde_json::json!("");
            let empty = fields.iter().filter(|(_, _, _, required, default)| *required && blank(default)).count();
            let filled = super::case_values::approval_values(&fields, &values);
            let still_empty = fields
                .iter()
                .filter(|(name, _, _, required, default)| *required && blank(default) && !filled.contains_key(name))
                .count();
            required_before += empty;
            required_after += still_empty;
            if empty > 0 {
                println!(
                    "RCA4 {id}: approval `{}` has {empty} required field(s) with no default: empty answer leaves {empty} empty, now {still_empty}",
                    node["id"].as_str().unwrap_or("?")
                );
            }
        }
    }
    println!(
        "RCA4 total: values of cases {with_values}, reached the agent before {value_used_before}, after {value_used_after}; required approval fields left empty before {required_before}, after {required_after}; \"no file written\" claims that the saved run's folder contradicts {contradicted} (the report said them; the harness now says so)"
    );
}

/// Item 378's rerun 9, uc08 (and uc03, uc07): a row of the settings table that a required field of a step reads was empty,
/// and the agent was saved as if it could run. Counts, on the saved agents of a recorded round, the agents the app now marks
/// not ready for that (`readiness::empty_settings`), with the catalog's required fields. No model.
/// `GRAPHRT_RCA_ROUND=<round> cargo test --lib agent_builder::live_eval::rca_harness::rca_empty_settings -- --ignored --nocapture`
#[tokio::test(flavor = "multi_thread")]
#[ignore = "needs the recorded round and the network to the plugin catalog; no model"]
async fn rca_empty_settings() {
    use crate::agent_builder::language::Language;
    use crate::agent_builder::settings_table;
    let round = PathBuf::from(shellexpand_home(&std::env::var("GRAPHRT_RCA_ROUND").expect("GRAPHRT_RCA_ROUND")));
    let credentials = Arc::new(CredentialStore::in_memory());
    let app_data = tempfile::tempdir().unwrap();
    let _ = APP_DATA.set(app_data.path().to_path_buf());
    let _plugins = plugin_service(app_data.path(), credentials).await;
    let cases: serde_json::Value = serde_json::from_str(CASES).expect("use-cases.json");
    let (mut agents, mut marked) = (0, 0);
    for case in cases.as_array().expect("cases") {
        let id = case["id"].as_str().unwrap_or_default();
        let dir = round.join("raw").join(id).join("graphrt-auto").join(format!("{id}-a1"));
        let Ok(flow) = std::fs::read_to_string(dir.join("flow.yaml")) else { continue };
        agents += 1;
        let table = std::fs::read_dir(dir.join("workspace").join("agent-files"))
            .ok()
            .and_then(|entries| {
                entries
                    .filter_map(Result::ok)
                    .find_map(|entry| std::fs::read_to_string(entry.path().join("config").join("settings.csv")).ok())
            })
            .unwrap_or_default();
        let found = settings_table::empty_required(&flow, &table);
        if found.is_empty() {
            println!("RCA9 {id}: no empty row that a required field reads");
        } else {
            marked += 1;
            println!("RCA9 {id}: {}", settings_table::empty_required_words(&found, Language::English));
        }
    }
    println!("RCA9 total: agents {agents}, marked not ready before saving {marked} (before the change: 0)");
}

/// Item 378's rerun 9, uc06 and uc09: the check against the request said "no .xlsx file was written (the run wrote no file)"
/// while the saved run of the same agent wrote its workbooks. Runs the check on the saved agents of a recorded round, with
/// its recorded checklist, the example files, the agent's real plugins and the fixture model, and prints for each case
/// what the check's run wrote and what the check said of the file. No model.
/// `GRAPHRT_RCA_ROUND=<round> GRAPHRT_UC_DATA=<folder> GRAPHRT_RCA_ONLY=uc06,uc09 cargo test --lib
/// agent_builder::live_eval::rca_harness::rca_check_files -- --ignored --nocapture`
#[tokio::test(flavor = "multi_thread")]
#[ignore = "needs the recorded round, its example files, node and the network to the plugin catalog; no model"]
async fn rca_check_files() {
    let round = PathBuf::from(shellexpand_home(&std::env::var("GRAPHRT_RCA_ROUND").expect("GRAPHRT_RCA_ROUND")));
    let data = PathBuf::from(shellexpand_home(&std::env::var("GRAPHRT_UC_DATA").expect("GRAPHRT_UC_DATA")));
    let only: Vec<String> = std::env::var("GRAPHRT_RCA_ONLY")
        .map(|list| list.split(',').map(|id| id.trim().to_owned()).collect())
        .unwrap_or_default();
    let credentials = Arc::new(CredentialStore::in_memory());
    let app_data = tempfile::tempdir().unwrap();
    let _ = APP_DATA.set(app_data.path().to_path_buf());
    let plugins = plugin_service(app_data.path(), credentials).await;
    let cases: serde_json::Value = serde_json::from_str(CASES).expect("use-cases.json");
    let (mut claims, mut wrote) = (0, 0);
    for case in cases.as_array().expect("cases") {
        let id = case["id"].as_str().unwrap_or_default();
        if !only.is_empty() && !only.iter().any(|wanted| wanted == id) {
            continue;
        }
        let dir = round.join("raw").join(id).join("graphrt-auto").join(format!("{id}-a1"));
        let (Ok(flow), Ok(check)) =
            (std::fs::read_to_string(dir.join("flow.yaml")), std::fs::read_to_string(dir.join("brief-check.json")))
        else {
            continue;
        };
        let check: serde_json::Value = serde_json::from_str(&check).expect("brief-check.json");
        let recorded = check["summary"].as_str().unwrap_or_default().to_owned();
        let paths: Vec<String> = case["example_files"]
            .as_array()
            .map(|names| {
                names
                    .iter()
                    .filter_map(|name| name.as_str())
                    .map(|name| data.join(name).display().to_string())
                    .collect()
            })
            .unwrap_or_default();
        if paths.is_empty() {
            continue;
        }
        let names: Vec<String> = ["duckdb", "excel-csv", "local-files", "pptx-template"].map(str::to_owned).to_vec();
        if let Err(error) = super::report::install_needed(&plugins, &names, &data, &data.join("out")).await {
            println!("RCA9F {id}: could not install the plugins: {error}");
            continue;
        }
        let request: &'static str =
            Box::leak(case["turns"][0].as_str().unwrap_or_default().to_owned().into_boxed_str());
        let replay = super::check_replay::Case {
            name: Box::leak(id.to_owned().into_boxed_str()),
            request,
            flow: Box::leak(flow.into_boxed_str()),
            // The items the model wrote: the app adds its own (`run`, `app_*`) to every checklist itself.
            checklist: Box::leak(
                serde_json::json!({ "items": check["checklist"]["items"].as_array().map(|items| {
                    items.iter().filter(|item| {
                        let id = item["id"].as_str().unwrap_or_default();
                        id != "run" && !id.starts_with("app_")
                    }).cloned().collect::<Vec<_>>()
                }) })
                .to_string()
                .into_boxed_str(),
            ),
            caught: &[],
            passed: &[],
            not_sent: &[],
            not_said: &[],
            cheap_breaks: false,
            cheap_needs_asking: false,
            agent_model_retry: true,
            max_fixes: 0,
            after: None,
            answered_before: false,
            before: None,
        };
        let (result, _) = super::check_replay::replay_with(&replay, paths).await;
        let claim = |text: &str| text.lines().any(|line| line.contains("file was written"));
        let (was, is) = (claim(&recorded), claim(&result.summary));
        for line in result.summary.lines().filter(|line| line.contains("file was written")) {
            println!("RCA9F {id}: {line}");
        }
        claims += usize::from(is);
        wrote += usize::from(was && !is);
        println!("RCA9F {id}: the round's check said no file written: {was}; the check now says it: {is}");
    }
    println!("RCA9F total: claims left {claims}; claims the round made that the check no longer makes {wrote}");
}
