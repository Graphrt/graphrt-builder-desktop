//! Item 378's run-fail proposal 3 (the file a document reads is in the saved agent), measured on the saved agents of recorded
//! rounds with no model. See `docs/rounds/run-fail/`.

use std::path::{Path, PathBuf};

use super::report::shellexpand_home;

const CASES: &str = include_str!("../../../fixtures/use-cases/use-cases.json");

/// The settings table a recorded run kept (`workspace/agent-files/<id>/config/settings.csv`).
fn settings_the_run_had(case_dir: &Path, id: &str) -> Option<String> {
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
        let had_file = settings_the_run_had(&case_dir, id).is_some();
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
