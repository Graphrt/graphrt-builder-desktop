//! A run of an agent imported from a project folder (`crate::projects`): the project's own
//! plugin runs from the folder with `sys.workflow_dir`, the sub workflow runs as a linked
//! workflow, the rules come from the prompt file, and a changed rule file is used by the
//! next run.

use super::*;
use crate::projects::tests::corner_shop;

const MAIN: &str = "workflows/monthly.yaml";

fn system_prompt(request: &ChatRequest) -> String {
    request
        .messages
        .iter()
        .filter(|message| matches!(message.role, graphrt_llm::Role::System))
        .map(|message| message.text())
        .collect::<Vec<_>>()
        .join("\n")
}

#[cfg(unix)]
#[tokio::test]
async fn an_imported_project_runs_its_plugin_sub_workflow_and_current_rules() {
    if std::process::Command::new("python3").arg("--version").output().is_err() {
        eprintln!("python3 is not installed: skipped");
        return;
    }
    let (_parent, root) = corner_shop();
    let model = Arc::new(MockModel::new(vec![MockModel::text("North sold 150."), MockModel::text("Short note.")]));
    let harness = harness_with_model(model.clone());
    harness.credentials.set_workflow_secret("SHOP_SIGNATURE", "The corner shop").unwrap();
    let plugins = crate::plugins::tests::Fixture::new();
    let _lock = crate::plugins::tests::ACTIVE_SNAPSHOT_LOCK.lock().await;
    plugins.service.link_project_plugin(&root.join("plugins/shop_sales")).await.unwrap();
    plugins.service.activate();
    let folder = root.to_string_lossy().into_owned();
    let agent = crate::projects::import(&folder, MAIN, &plugins.service, &harness.credentials, &harness.db).unwrap();

    let run = harness.runs.start_run(&agent.id, RunTrigger::Manual, json!({"month": "2026-10"})).await.unwrap();
    wait_for_status(&harness.sink, &run.id, RunStatus::Succeeded).await;

    let outputs = harness.db.get_run(&run.id).unwrap().outputs.unwrap();
    // north: 120 + 30, south: 75, from data/sales.csv found through `sys.workflow_dir`.
    assert_eq!(outputs["totals"], json!([150, 75]));
    assert_eq!(outputs["note"], json!("North sold 150."));
    assert!(system_prompt(&model.requests()[0]).contains("You write a two sentence sales note"));

    // The rule file changes: the next run uses it, as a new version.
    std::fs::write(root.join("rules/note.md"), "Write one short sentence.\n").unwrap();
    let second = harness.runs.start_run(&agent.id, RunTrigger::Manual, json!({"month": "2026-10"})).await.unwrap();
    wait_for_status(&harness.sink, &second.id, RunStatus::Succeeded).await;

    assert_eq!(second.agent_version, agent.current_version + 1);
    assert!(system_prompt(&model.requests()[1]).contains("Write one short sentence."));
    crate::plugins::active::publish(None);
}
