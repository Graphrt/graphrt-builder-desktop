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

#[cfg_attr(not(feature = "desktop"), ignore = "project plugins and credential files are refused in Studio builds")]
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

/// `plugin_env` of graphrt.yaml names the sales file the project's plugin reads: the run uses
/// it, a `./` path is read against the project folder, and nothing of it stays for later runs.
#[cfg_attr(not(feature = "desktop"), ignore = "project plugins and credential files are refused in Studio builds")]
#[tokio::test]
async fn plugin_env_of_the_project_reaches_its_plugin_for_its_runs_only() {
    if std::process::Command::new("python3").arg("--version").output().is_err() {
        eprintln!("python3 is not installed: skipped");
        return;
    }
    let (_parent, root) = corner_shop();
    std::fs::write(root.join("data/october.csv"), "month,store,amount\n2026-10,north,7\n2026-10,south,5\n").unwrap();
    let config = std::fs::read_to_string(root.join("graphrt.yaml")).unwrap();
    std::fs::write(root.join("graphrt.yaml"), config.replace("./data/sales.csv", "./data/october.csv")).unwrap();
    let model = Arc::new(MockModel::new(vec![MockModel::text("Note one."), MockModel::text("Note two.")]));
    let harness = harness_with_model(model);
    harness.credentials.set_workflow_secret("SHOP_SIGNATURE", "The corner shop").unwrap();
    let plugins = crate::plugins::tests::Fixture::new();
    let _lock = crate::plugins::tests::ACTIVE_SNAPSHOT_LOCK.lock().await;
    plugins.service.link_project_plugin(&root.join("plugins/shop_sales")).await.unwrap();
    plugins.service.activate();
    let folder = root.to_string_lossy().into_owned();
    let agent = crate::projects::import(&folder, MAIN, &plugins.service, &harness.credentials, &harness.db).unwrap();
    // The setting counts as given: the plugin's page does not ask for it.
    let given = crate::projects::plugin_env_of(&harness.db, &agent.id);
    assert_eq!(given["shop_sales"]["SHOP_SALES_FILE"], root.join("data/october.csv").display().to_string());
    // The plugin's step is in the sub workflow.
    let sub_workflow = std::fs::read_to_string(root.join("workflows/store-total.yaml")).unwrap();
    let asked = plugins.service.requirements(&sub_workflow).unwrap().remove(0);
    assert_eq!(asked.missing_config, ["SHOP_SALES_FILE"]);
    let requirement = plugins.service.requirements_with(&sub_workflow, &given).unwrap().remove(0);
    assert!(requirement.missing_config.is_empty(), "{requirement:?}");

    let run = harness.runs.start_run(&agent.id, RunTrigger::Manual, json!({"month": "2026-10"})).await.unwrap();
    wait_for_status(&harness.sink, &run.id, RunStatus::Succeeded).await;
    assert_eq!(harness.db.get_run(&run.id).unwrap().outputs.unwrap()["totals"], json!([7, 5]));

    // Without plugin_env the plugin falls back to data/sales.csv: the value was this run's only.
    let without: String = config
        .lines()
        .filter(|line| {
            !line.contains("shop_sales") && !line.contains("SHOP_SALES_FILE") && !line.starts_with("plugin_env")
        })
        .collect::<Vec<_>>()
        .join("\n");
    std::fs::write(root.join("graphrt.yaml"), without).unwrap();
    let second = harness.runs.start_run(&agent.id, RunTrigger::Manual, json!({"month": "2026-10"})).await.unwrap();
    wait_for_status(&harness.sink, &second.id, RunStatus::Succeeded).await;
    assert_eq!(harness.db.get_run(&second.id).unwrap().outputs.unwrap()["totals"], json!([150, 75]));

    // A variable the plugin does not ask for stops the run before it is recorded.
    std::fs::write(root.join("graphrt.yaml"), config.replace("SHOP_SALES_FILE", "SHOP_SALES_FILES")).unwrap();
    let error = harness.runs.start_run(&agent.id, RunTrigger::Manual, json!({"month": "2026-10"})).await.unwrap_err();
    assert!(error.to_string().contains("does not ask for SHOP_SALES_FILES"), "{error}");
    crate::plugins::active::publish(None);
}

/// The made-up inbox report reads mail with a catalog plugin the project does not bring.
const INBOX_WORKFLOW: &str = r#"
version: "1"
name: inbox-report
graph:
  nodes:
    - { id: start, type: start }
    - { id: inbox, type: fixture-mail.list_inbox, title: Read the inbox }
    - id: end
      type: end
      outputs:
        - { variable: mails, value_selector: [inbox, data] }
  edges:
    - { source: start, target: inbox }
    - { source: inbox, target: end }
"#;

/// A catalog plugin the workflows use but the project does not bring is no import problem:
/// the agent asks to install it like any agent (requirements, `MissingPlugins` on a run).
#[tokio::test]
async fn a_catalog_plugin_the_project_does_not_bring_is_installed_like_for_any_agent() {
    let (_parent, root) = corner_shop();
    std::fs::write(root.join("workflows/inbox.yaml"), INBOX_WORKFLOW).unwrap();
    let harness = harness_with_answers(&[]);
    let plugins = crate::plugins::tests::fixture_with_known_catalog().await;
    let folder = root.to_string_lossy().into_owned();
    let main = "workflows/inbox.yaml";

    let summary =
        crate::projects::inspect(&folder, Some(main), &plugins.service, &harness.credentials, &harness.db).unwrap();
    assert_eq!(summary.problems, Vec::<String>::new());
    let agent = crate::projects::import(&folder, main, &plugins.service, &harness.credentials, &harness.db).unwrap();

    let requirement = plugins.service.requirements(&agent.flow_yaml).unwrap().remove(0);
    assert_eq!((requirement.name.as_str(), requirement.installed), ("fixture-mail", false));
    let _lock = crate::plugins::tests::ACTIVE_SNAPSHOT_LOCK.lock().await;
    crate::plugins::active::publish(None);
    let error = harness.runs.start_run(&agent.id, RunTrigger::Manual, json!({})).await.unwrap_err();
    assert!(matches!(&error, AppError::MissingPlugins(names) if names == &["fixture-mail".to_owned()]), "{error:?}");

    // A plugin neither the project, the app nor the catalog has is still a problem.
    std::fs::write(root.join("workflows/inbox.yaml"), INBOX_WORKFLOW.replace("fixture-mail", "made-up-mail")).unwrap();
    let unknown =
        crate::projects::inspect(&folder, Some(main), &plugins.service, &harness.credentials, &harness.db).unwrap();
    assert!(unknown.problems.iter().any(|problem| problem.contains("made-up-mail")), "{:?}", unknown.problems);
}
