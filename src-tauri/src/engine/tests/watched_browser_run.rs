//! A test run the person watches (`RunManager::start_run_watched`): every `browser-automation.open`
//! step of the run asks for a visible, framed window and the plugin process knows the screen, while the
//! saved agent and its normal runs stay headless. A stand-in plugin
//! (`fixtures/plugins/browser-open-fake`) reports what `open` was given.

use super::*;

const FAKE_PLUGIN: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/fixtures/plugins/browser-open-fake/browser-automation");

const FLOW: &str = r#"
version: "1"
name: watch-me
graph:
  nodes:
    - { id: start, type: start }
    - { id: open, type: browser-automation.open, url: "https://tugas.example.com/board" }
    - id: end
      type: end
      outputs:
        - { variable: given, value_selector: [open, data] }
  edges:
    - { source: start, target: open }
    - { source: open, target: end }
"#;

async fn run_with(watched: bool) -> (serde_json::Value, String) {
    let home = tempfile::tempdir().unwrap();
    let folder = home.path().join("plugin-source").join("browser-automation");
    std::fs::create_dir_all(&folder).unwrap();
    for file in ["graphrt-plugin.json", "plugin.py"] {
        std::fs::copy(std::path::Path::new(FAKE_PLUGIN).join(file), folder.join(file)).unwrap();
    }
    let harness = harness_with_answers(&[]);
    let plugins = crate::plugins::tests::Fixture::new();
    plugins.service.link_project_plugin(&folder).await.unwrap();
    let _lock = crate::plugins::tests::ACTIVE_SNAPSHOT_LOCK.lock().await;
    plugins.service.activate();
    let agent = create_agent(&harness.db, FLOW);

    let run = if watched {
        harness.runs.start_run_watched(&agent.id, RunTrigger::Test, json!({})).await.unwrap()
    } else {
        harness.runs.start_run_with_chosen_files(&agent.id, RunTrigger::Test, json!({})).await.unwrap()
    };
    wait_for_status(&harness.sink, &run.id, RunStatus::Succeeded).await;
    crate::plugins::active::publish(None);
    let outputs = harness.db.get_run(&run.id).unwrap().outputs.unwrap();
    (outputs["given"].clone(), harness.db.get_agent(&agent.id).unwrap().flow_yaml)
}

#[tokio::test]
async fn a_watched_test_opens_a_visible_framed_window_on_a_process_that_knows_the_screen() {
    if std::process::Command::new("python3").arg("--version").output().is_err() {
        eprintln!("python3 is not installed: skipped");
        return;
    }
    let display = std::env::var("DISPLAY").unwrap_or_else(|_| "none".into());

    let (watched, saved) = run_with(true).await;
    let (normal, _) = run_with(false).await;

    assert_eq!(watched["headed"], json!(true));
    assert_eq!(watched["highlight"], json!(true));
    assert_eq!(watched["display"], json!(display));
    // The agent the person keeps is not changed, and its normal runs are hidden and get no screen.
    assert!(!saved.contains("headed"), "{saved}");
    assert_eq!(normal["headed"], json!(false));
    assert_eq!(normal["highlight"], json!(false));
    assert_eq!(normal["display"], json!("none"));
}
