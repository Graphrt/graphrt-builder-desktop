//! An agent made in the app whose steps read and write local files with a plugin
//! (`agent_files::abilities::LOCAL_FILE_PLUGINS`): its workspace is its project folder. The
//! picked template is copied to `uploads/`, the plugin reads below the workspace and saves to
//! its `reports/` folder unless the person chose folders, `sys.workflow_dir` is the workspace,
//! and the saved deck is a file of the run. A stand-in `pptx-template` plugin
//! (`fixtures/plugins/local-file-fakes`) reports what it was given.

use super::*;

const FAKE_PLUGIN: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/fixtures/plugins/local-file-fakes/pptx-template");

/// As the report builder writes it: the picked file at `uploads/<name>`, a bare output name,
/// the deck path as the run's output.
const MONTHLY_DECK_FLOW: &str = r#"
version: "1"
name: monthly-deck
graph:
  nodes:
    - id: start
      type: start
      variables:
        - { variable: last_deck, type: file, required: true, label: Last month's deck }
    - id: fill
      type: pptx-template.fill
      title: Fill the deck
      template: "uploads/{{#start.last_deck#}}"
      output_name: report-2026-11.pptx
    - id: end
      type: end
      outputs:
        - { variable: deck, value_selector: [fill, data, deck] }
        - { variable: given, value_selector: [fill, data] }
  edges:
    - { source: start, target: fill }
    - { source: fill, target: end }
"#;

fn python_is_missing() -> bool {
    let missing = std::process::Command::new("python3").arg("--version").output().is_err();
    if missing {
        eprintln!("python3 is not installed: skipped");
    }
    missing
}

struct Rig {
    home: tempfile::TempDir,
    harness: Harness,
    files: Arc<crate::agent_files::AgentFiles>,
    plugins: crate::plugins::tests::Fixture,
}

/// A harness with agent workspaces and the stand-in plugin installed (not trusted).
async fn rig() -> Rig {
    let home = tempfile::tempdir().unwrap();
    let plugin_folder = home.path().join("plugin-source").join("pptx-template");
    std::fs::create_dir_all(&plugin_folder).unwrap();
    for file in ["graphrt-plugin.json", "plugin.py"] {
        std::fs::copy(std::path::Path::new(FAKE_PLUGIN).join(file), plugin_folder.join(file)).unwrap();
    }
    let files = Arc::new(crate::agent_files::AgentFiles::new(&home.path().join("app-data")));
    let mut harness = harness_with_answers(&[]);
    harness.runs = harness.runs.with_agent_files(files.clone());
    let plugins = crate::plugins::tests::Fixture::new();
    plugins.service.link_project_plugin(&plugin_folder).await.unwrap();
    Rig { home, harness, files, plugins }
}

impl Rig {
    fn template(&self) -> std::path::PathBuf {
        let path = self.home.path().join("October deck.pptx");
        std::fs::write(&path, "sales of {{month}}").unwrap();
        path
    }

    async fn run(&self, agent: &Agent) -> (Run, serde_json::Value) {
        let inputs = json!({ "last_deck": self.template() });
        let run = self.harness.runs.start_run_with_chosen_files(&agent.id, RunTrigger::Test, inputs).await.unwrap();
        wait_for_status(&self.harness.sink, &run.id, RunStatus::Succeeded).await;
        let outputs = self.harness.db.get_run(&run.id).unwrap().outputs.unwrap();
        (run, outputs)
    }
}

#[tokio::test]
async fn a_plugin_step_works_in_the_agent_folder_and_its_deck_is_a_file_of_the_run() {
    if python_is_missing() {
        return;
    }
    let rig = rig().await;
    let _lock = crate::plugins::tests::ACTIVE_SNAPSHOT_LOCK.lock().await;
    rig.plugins.service.activate();
    let agent = create_agent(&rig.harness.db, MONTHLY_DECK_FLOW);

    let (run, outputs) = rig.run(&agent).await;
    crate::plugins::active::publish(None);

    let folder = rig.files.agent_folder(&agent.id).unwrap();
    let given = &outputs["given"];
    assert_eq!(given["input_dirs"], json!([folder.display().to_string()]));
    assert_eq!(given["output_dir"], json!(folder.join("reports").display().to_string()));
    assert_eq!(given["workflow_dir"], json!(folder.display().to_string()));
    // The picked template was copied to uploads/ and read from there.
    let deck = folder.join("reports").join("report-2026-11.pptx");
    assert_eq!(outputs["deck"], json!(deck.display().to_string()));
    assert_eq!(std::fs::read_to_string(&deck).unwrap(), "SALES OF {{MONTH}}");
    assert!(folder.join("uploads").join("October deck.pptx").is_file());

    let events: Vec<serde_json::Value> =
        rig.harness.db.list_run_events(&run.id).unwrap().into_iter().map(|record| record.event).collect();
    let cards = rig.files.run_file_cards(&agent.id, &events).await.unwrap();
    let shown: Vec<(&str, &str)> = cards.iter().map(|card| (card.reference.as_str(), card.name.as_str())).collect();
    assert_eq!(shown, [("workspace:reports/report-2026-11.pptx", "report-2026-11.pptx")]);
}

#[tokio::test]
async fn folders_the_person_chose_are_kept() {
    if python_is_missing() {
        return;
    }
    let rig = rig().await;
    let decks = tempfile::tempdir().unwrap();
    let decks_folder = std::fs::canonicalize(decks.path()).unwrap().display().to_string();
    crate::plugins::tests::trust(&rig.plugins.service, "pptx-template").await.unwrap();
    rig.plugins.service.set_config("pptx-template", "PPTX_TEMPLATE_OUTPUT_DIR", &decks_folder).await.unwrap();
    let _lock = crate::plugins::tests::ACTIVE_SNAPSHOT_LOCK.lock().await;
    rig.plugins.service.activate();
    let agent = create_agent(&rig.harness.db, MONTHLY_DECK_FLOW);

    let (run, outputs) = rig.run(&agent).await;
    crate::plugins::active::publish(None);

    let folder = rig.files.agent_folder(&agent.id).unwrap();
    // The output folder is the person's; the input folder they left empty is the workspace.
    assert_eq!(outputs["given"]["output_dir"], json!(decks_folder));
    assert_eq!(outputs["given"]["input_dirs"], json!([folder.display().to_string()]));
    assert!(std::path::Path::new(&decks_folder).join("report-2026-11.pptx").is_file());
    assert!(!folder.join("reports").exists());
    // A deck outside the agent's folder is no workspace file (the run summary lists it by path).
    let events: Vec<serde_json::Value> =
        rig.harness.db.list_run_events(&run.id).unwrap().into_iter().map(|record| record.event).collect();
    assert!(rig.files.run_file_cards(&agent.id, &events).await.unwrap().is_empty());
}

/// Another agent's flow without local-file plugins gets no folder and no `sys.workflow_dir`.
#[tokio::test]
async fn an_agent_without_local_file_plugins_gets_no_folder() {
    let home = tempfile::tempdir().unwrap();
    let files = Arc::new(crate::agent_files::AgentFiles::new(&home.path().join("app-data")));
    let mut harness = harness_with_answers(&[]);
    harness.runs = harness.runs.with_agent_files(files.clone());
    let agent = create_agent(&harness.db, SIMPLE_ANSWER);
    let folders = harness.runs.run_folders(&agent.id, &agent.flow_yaml, None).unwrap();
    assert!(folders.plugin_env.is_empty());
    assert!(folders.agent_folder.is_none());
    assert!(!home.path().join("app-data").join(crate::agent_files::AGENT_FILES_DIR_NAME).exists());
}

/// A project unpacked from a zip (Graphrt Studio imports no other kind) whose `plugin_env` Studio
/// dropped: the project folder is the agent's workspace, so the picked file is `uploads/<name>`
/// beside `templates/`, the plugin reads and saves there, and the deck is a file of the run.
#[tokio::test]
async fn an_imported_project_uses_its_folder_for_uploads_and_files_made() {
    if python_is_missing() {
        return;
    }
    let rig = rig().await;
    let project = rig.home.path().join("app-data").join("projects/uploaded/deck-project");
    std::fs::create_dir_all(project.join("workflows")).unwrap();
    std::fs::write(project.join("workflows/monthly.yaml"), MONTHLY_DECK_FLOW).unwrap();
    let project = std::fs::canonicalize(&project).unwrap();
    let _lock = crate::plugins::tests::ACTIVE_SNAPSHOT_LOCK.lock().await;
    rig.plugins.service.activate();
    let agent = crate::projects::import(
        &project.to_string_lossy(),
        "workflows/monthly.yaml",
        &rig.plugins.service,
        &rig.harness.credentials,
        &rig.harness.db,
    )
    .unwrap();

    let (run, outputs) = rig.run(&agent).await;
    crate::plugins::active::publish(None);

    assert_eq!(rig.files.agent_folder(&agent.id).unwrap(), project);
    assert_eq!(outputs["given"]["input_dirs"], json!([project.display().to_string()]));
    let deck = project.join("reports").join("report-2026-11.pptx");
    assert_eq!(outputs["deck"], json!(deck.display().to_string()));
    assert_eq!(std::fs::read_to_string(&deck).unwrap(), "SALES OF {{MONTH}}");
    assert!(project.join("uploads").join("October deck.pptx").is_file());
    let events: Vec<serde_json::Value> =
        rig.harness.db.list_run_events(&run.id).unwrap().into_iter().map(|record| record.event).collect();
    let cards = rig.files.run_file_cards(&agent.id, &events).await.unwrap();
    let shown: Vec<&str> = cards.iter().map(|card| card.reference.as_str()).collect();
    assert_eq!(shown, ["workspace:reports/report-2026-11.pptx"]);

    // Deleting the agent removes the link, never the project.
    rig.files.forget_agent(&agent.id).unwrap();
    assert!(project.join("workflows/monthly.yaml").is_file());
}

/// A project folder the person pointed at (not unpacked by the app) is never used as a workspace.
#[tokio::test]
async fn a_folder_the_app_did_not_unpack_is_not_a_workspace() {
    let home = tempfile::tempdir().unwrap();
    let files = crate::agent_files::AgentFiles::new(&home.path().join("app-data"));
    let mine = home.path().join("my-project");
    std::fs::create_dir_all(&mine).unwrap();
    assert!(!files.use_project_folder("agent-1", &mine, false).unwrap());
    assert!(!home.path().join("app-data").join(crate::agent_files::AGENT_FILES_DIR_NAME).exists());
}
