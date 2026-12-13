//! Item 378's run-fail proposal 1 (the guards of personal data check the users' data, not the owner's), measured on the saved
//! agents of recorded rounds with no model. See `docs/rounds/run-fail/`.

use std::path::{Path, PathBuf};
use std::sync::Arc;

use super::report::{plugin_service, shellexpand_home, APP_DATA};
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

/// What the guards of a built document do to the owner's own data (item 378, RCA proposal 1): `(model steps whose engine
/// guard would stop on the owner's data, text-checks over the owner's settings)`. The owner's data is the context of a
/// `knowledge-retrieval` step and the rows of a `duckdb.query` that reads only `config/*.csv`; a model step that reads
/// either with `pii_guard: block` stops on the address or the number the owner wrote, and a `text-check` over the
/// settings stops on the address that the settings are for.
fn owner_data_guards(flow_yaml: &str, settings_csv: Option<&str>) -> (usize, usize) {
    let Ok(document) = serde_saphyr::from_str::<serde_json::Value>(flow_yaml) else { return (0, 0) };
    let Some(nodes) = document.pointer("/graph/nodes").and_then(|nodes| nodes.as_array()) else { return (0, 0) };
    let kind = |node: &serde_json::Value| node["type"].as_str().unwrap_or_default().to_owned();
    let id = |node: &serde_json::Value| node["id"].as_str().unwrap_or_default().to_owned();
    let owner_steps: Vec<String> = nodes
        .iter()
        .filter(|node| kind(node) == "knowledge-retrieval" || crate::agent_builder::owner_data::is_owner_source(node))
        .map(id)
        .collect();
    // The rows of the owner's table that hold an address or a number: only reading one of them stops a guarded step.
    let contact_keys: Vec<String> = settings_csv
        .map(crate::agent_builder::literal_contacts::contact_settings)
        .unwrap_or_default()
        .into_iter()
        .map(|(key, _)| key)
        .collect();
    let guarded = nodes
        .iter()
        .filter(|node| node["pii_guard"] == "block")
        .filter(|node| {
            let text = node.to_string();
            owner_steps.iter().any(|step| {
                let retrieval = nodes.iter().any(|n| id(n) == *step && kind(n) == "knowledge-retrieval");
                if retrieval {
                    return text.contains(&format!("{{{{#{step}.")) || text.contains(&format!("\"{step}\""));
                }
                contact_keys.iter().any(|key| {
                    text.contains(&format!("{{{{#{step}.data.value.{key}#}}}}"))
                        || text.contains(&format!("{{{{#{step}.data.facts.{key}#}}}}"))
                })
            })
        })
        .count();
    let checks = nodes
        .iter()
        .filter(|node| kind(node) == "text-check")
        .filter(|node| {
            let root = node["text"].as_array().and_then(|parts| parts.first()).and_then(|part| part.as_str());
            root.is_some_and(|root| owner_steps.iter().any(|step| step == root))
        })
        .count();
    (guarded, checks)
}

/// The folder of the agent's files a recorded run kept (`workspace/agent-files/<id>/config/settings.csv`).
fn recorded_settings(case_dir: &Path, id: &str) -> Option<String> {
    let agent_files = case_dir.join("graphrt-auto").join(format!("{id}-a1")).join("workspace").join("agent-files");
    std::fs::read_dir(agent_files)
        .ok()?
        .filter_map(Result::ok)
        .find_map(|entry| std::fs::read_to_string(entry.path().join("config").join("settings.csv")).ok())
}

/// Item 378's proposal 1 (the guards of personal data check the users' data, not the owner's) on the final agents of a
/// recorded round: the guards that stop on the owner's own data before and after the app's rules of this proposal are
/// applied to the saved document, and what the trial run (the engine, a made-up model) says of the document before and
/// after. No model. `GRAPHRT_RCA_ROUND=<round> GRAPHRT_UC_DATA=<folder> cargo test --lib
/// agent_builder::live_eval::rca_replay::rca_owner -- --ignored --nocapture`
#[tokio::test(flavor = "multi_thread")]
#[ignore = "needs the recorded round, its example files, node and the network to the plugin catalog; no model"]
async fn rca_owner() {
    use crate::agent_builder::language::Language;
    let round = PathBuf::from(shellexpand_home(&std::env::var("GRAPHRT_RCA_ROUND").expect("GRAPHRT_RCA_ROUND")));
    let data = PathBuf::from(shellexpand_home(&std::env::var("GRAPHRT_UC_DATA").expect("GRAPHRT_UC_DATA")));
    let credentials = Arc::new(CredentialStore::in_memory());
    let app_data = tempfile::tempdir().unwrap();
    let _ = APP_DATA.set(app_data.path().to_path_buf());
    let _plugins = plugin_service(app_data.path(), credentials).await;
    let cases: serde_json::Value = serde_json::from_str(CASES).expect("use-cases.json");
    let db = Database::open_in_memory().unwrap();
    let (mut guards_before, mut guards_after, mut checks_before, mut checks_after) = (0, 0, 0, 0);
    let (mut stopped_before, mut stopped_after, mut seen) = (0, 0, 0);
    for case in cases.as_array().expect("cases") {
        let id = case["id"].as_str().unwrap_or_default();
        let case_dir = round.join("raw").join(id);
        let flow_path = case_dir.join("graphrt-auto").join(format!("{id}-a1")).join("flow.yaml");
        let Ok(flow) = std::fs::read_to_string(&flow_path) else { continue };
        seen += 1;
        let job = case["turns"]
            .as_array()
            .map(|turns| turns.iter().filter_map(|t| t.as_str()).collect::<Vec<_>>().join("\n"))
            .unwrap_or_default();
        let paths = files_of(case, "example_files", &data);
        let files = match crate::agent_builder::file_structure::attached_files_note(&paths).await {
            Ok(Some(attached)) => attached.files,
            _ => Vec::new(),
        };
        let settings =
            recorded_settings(&case_dir, id).or_else(|| crate::agent_builder::settings_table::skeleton(&flow));
        let language = if case["language"] == "id" { Language::Indonesian } else { Language::English };
        // What the build does to a draft, for this proposal.
        let after = crate::agent_builder::owner_data::drop_owner_checks(flow.clone());
        let after = crate::agent_builder::pii_guard::add_pii_protection(
            after,
            &files,
            crate::agent_builder::pii_guard::pii_mask_available(),
            &job,
        );
        let after = crate::agent_builder::literal_contacts::leave_literals_out(after);
        let after = crate::agent_builder::literal_contacts::leave_setting_reads_out(after, settings.as_deref());
        let (guards, checks) = owner_data_guards(&flow, settings.as_deref());
        let (guards_now, checks_now) = owner_data_guards(&after, settings.as_deref());
        let trial = |yaml: &str| {
            let samples =
                crate::agent_builder::dry_run::Samples { db: &db, paths: &paths, settings: settings.as_deref() };
            let paths = paths.clone();
            let yaml = yaml.to_owned();
            let files = files.clone();
            async move {
                crate::agent_builder::dry_run::check(&yaml, &files, samples, language).await;
                crate::agent_builder::dry_run::take_records(&paths).pop().map_or("none".to_owned(), |record| {
                    format!("{} {}", record.status, record.reason.chars().take(70).collect::<String>())
                })
            }
        };
        let (trial_before, trial_after) = (trial(&flow).await, trial(&after).await);
        let owner_stop =
            |status: &str| status.contains("owner") || status.contains("text check") || status.contains("pii");
        stopped_before += usize::from(owner_stop(&trial_before));
        stopped_after += usize::from(owner_stop(&trial_after));
        guards_before += guards;
        guards_after += guards_now;
        checks_before += checks;
        checks_after += checks_now;
        println!(
            "RCA1 {id}: engine guards on the owner's data {guards} -> {guards_now}; text-checks over the owner's settings {checks} -> {checks_now}; trial [{trial_before}] -> [{trial_after}]"
        );
    }
    println!(
        "RCA1 total ({seen} agents): engine guards on the owner's data {guards_before} -> {guards_after}; text-checks over the owner's settings {checks_before} -> {checks_after}; trials stopped by personal data {stopped_before} -> {stopped_after}"
    );
}
