//! An imported project whose workflows make documents with a plugin that reads from folders its
//! own setting lists, but that is not one of `agent_files::abilities::LOCAL_FILE_PLUGINS`
//! (`document-templates.render_pdf` and `DOCUMENT_TEMPLATES_INPUT_DIRS` /
//! `..._OUTPUT_DIR`). In Graphrt Studio a project's `plugin_env` is dropped, so the project gets
//! the folders an agent made in the app gets: the project folder for reading, its `reports/` for
//! saving. The folders never reach outside the project, and a folder a person pointed at (not a
//! copy the app unpacked) gets none, as before. A stand-in plugin
//! (`fixtures/plugins/local-file-fakes/document-templates`) reports what it was given.

use super::*;

const FAKE_PLUGIN: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/fixtures/plugins/local-file-fakes/document-templates");

/// The weekly report of a project: its own template, a PDF made from it.
const WEEKLY_PDF_FLOW: &str = r#"
version: "1"
name: weekly-pdf
graph:
  nodes:
    - id: start
      type: start
    - id: pdf
      type: document-templates.render_pdf
      title: Make the PDF
      template: templates/weekly.txt
      output_name: weekly-2026-52.pdf
    - id: end
      type: end
      outputs:
        - { variable: given, value_selector: [pdf, data] }
  edges:
    - { source: start, target: pdf }
    - { source: pdf, target: end }
"#;

/// A main workflow without the plugin that runs the project's other workflow, which makes the PDF.
const MAIN_RUNS_LINKED_FLOW: &str = r#"
version: "1"
name: weekly-report
graph:
  nodes:
    - id: start
      type: start
    - id: make_pdf
      type: workflow
      workflow: weekly-pdf
    - id: end
      type: end
      outputs:
        - { variable: given, value_selector: [make_pdf, given] }
  edges:
    - { source: start, target: make_pdf }
    - { source: make_pdf, target: end }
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

/// A harness with agent workspaces and the stand-in plugin installed (not trusted, as in Graphrt
/// Studio's team where the report came from: no setting of the team reaches it).
async fn rig() -> Rig {
    let home = tempfile::tempdir().unwrap();
    let plugin_folder = home.path().join("plugin-source").join("document-templates");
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
    /// A project at `folder` (below the home folder) with `workflows` and its template.
    fn project(&self, folder: &str, workflows: &[(&str, &str)]) -> std::path::PathBuf {
        let project = self.home.path().join(folder);
        std::fs::create_dir_all(project.join("workflows")).unwrap();
        std::fs::create_dir_all(project.join("templates")).unwrap();
        std::fs::write(project.join("templates/weekly.txt"), "sales of week 52").unwrap();
        for (file, yaml) in workflows {
            std::fs::write(project.join("workflows").join(file), yaml).unwrap();
        }
        std::fs::canonicalize(&project).unwrap()
    }

    /// A project the app unpacked from a zip (`<app data>/projects/uploaded/<name>`).
    fn unpacked_project(&self, workflows: &[(&str, &str)]) -> std::path::PathBuf {
        self.project("app-data/projects/uploaded/weekly-report", workflows)
    }

    fn import(&self, project: &std::path::Path, main: &str) -> Agent {
        crate::projects::import(
            &project.to_string_lossy(),
            main,
            &self.plugins.service,
            &self.harness.credentials,
            &self.harness.db,
        )
        .unwrap()
    }

    async fn run(&self, agent: &Agent) -> serde_json::Value {
        let run = self.harness.runs.start_run_with_chosen_files(&agent.id, RunTrigger::Test, json!({})).await.unwrap();
        wait_for_status(&self.harness.sink, &run.id, RunStatus::Succeeded).await;
        self.harness.db.get_run(&run.id).unwrap().outputs.unwrap()
    }

    /// The plugin settings a run of the imported `agent` gets, as the run reads them.
    fn run_folders(&self, agent: &Agent) -> RunFolders {
        let (agent, project) = crate::projects::prepare_run(&self.harness.db, agent.clone()).unwrap();
        self.harness.runs.run_folders(&agent.id, &agent.flow_yaml, project.as_ref()).unwrap()
    }
}

/// Every folder value of `env`, split at commas (a setting that lists folders).
fn folder_values(env: &crate::plugins::run_env::PluginEnv) -> Vec<std::path::PathBuf> {
    env.values()
        .flat_map(|values| values.values())
        .flat_map(|value| value.split(','))
        .map(|value| std::path::PathBuf::from(value.trim()))
        .collect()
}

#[tokio::test]
async fn an_imported_project_makes_a_pdf_from_its_own_template() {
    if python_is_missing() {
        return;
    }
    let rig = rig().await;
    let project = rig.unpacked_project(&[("weekly-pdf.yaml", WEEKLY_PDF_FLOW)]);
    let _lock = crate::plugins::tests::ACTIVE_SNAPSHOT_LOCK.lock().await;
    rig.plugins.service.activate();
    let agent = rig.import(&project, "workflows/weekly-pdf.yaml");

    let outputs = rig.run(&agent).await;
    crate::plugins::active::publish(None);

    let given = &outputs["given"];
    assert_eq!(given["input_dirs"], json!([project.display().to_string()]));
    assert_eq!(given["output_dir"], json!(project.join("reports").display().to_string()));
    let pdf = project.join("reports").join("weekly-2026-52.pdf");
    assert_eq!(given["path"], json!(pdf.display().to_string()));
    assert_eq!(std::fs::read_to_string(&pdf).unwrap(), "SALES OF WEEK 52");
}

#[tokio::test]
async fn a_workflow_the_project_runs_makes_the_pdf_too() {
    if python_is_missing() {
        return;
    }
    let rig = rig().await;
    let project =
        rig.unpacked_project(&[("weekly-report.yaml", MAIN_RUNS_LINKED_FLOW), ("weekly-pdf.yaml", WEEKLY_PDF_FLOW)]);
    let _lock = crate::plugins::tests::ACTIVE_SNAPSHOT_LOCK.lock().await;
    rig.plugins.service.activate();
    let agent = rig.import(&project, "workflows/weekly-report.yaml");

    let outputs = rig.run(&agent).await;
    crate::plugins::active::publish(None);

    assert_eq!(outputs["given"]["input_dirs"], json!([project.display().to_string()]));
    assert_eq!(outputs["given"]["output_dir"], json!(project.join("reports").display().to_string()));
    assert!(project.join("reports").join("weekly-2026-52.pdf").is_file());
}

/// The folders the plugin gets are the project folder and its `reports/`, nothing above it, and
/// in Graphrt Studio a project cannot name others: its `plugin_env` is dropped.
#[tokio::test]
async fn the_folders_of_an_imported_project_stay_inside_it() {
    let rig = rig().await;
    let project =
        rig.unpacked_project(&[("weekly-report.yaml", MAIN_RUNS_LINKED_FLOW), ("weekly-pdf.yaml", WEEKLY_PDF_FLOW)]);
    std::fs::write(
        project.join("graphrt.yaml"),
        "plugin_env:\n  document-templates:\n    DOCUMENT_TEMPLATES_INPUT_DIRS: /etc\n    DOCUMENT_TEMPLATES_OUTPUT_DIR: /tmp\n",
    )
    .unwrap();
    let _lock = crate::plugins::tests::ACTIVE_SNAPSHOT_LOCK.lock().await;
    rig.plugins.service.activate();
    let agent = rig.import(&project, "workflows/weekly-report.yaml");

    let (agent, run) = crate::projects::prepare_run(&rig.harness.db, agent).unwrap();
    let mut run = run.unwrap();
    // What Graphrt Studio reads of the project's config (`config::find` without the desktop feature).
    let mut config = crate::projects::config::find(&project).unwrap().unwrap();
    config.confine_to(&project).unwrap();
    assert!(config.plugin_env.is_empty(), "Studio drops a project's plugin_env");
    run.plugin_env = config.plugin_env;
    let folders = rig.harness.runs.run_folders(&agent.id, &agent.flow_yaml, Some(&run)).unwrap();
    crate::plugins::active::publish(None);

    assert!(folders.plugin_env.project.is_empty());
    let defaults = &folders.plugin_env.defaults;
    assert_eq!(defaults.keys().collect::<Vec<_>>(), ["document-templates"]);
    let values = folder_values(defaults);
    assert_eq!(values, [project.clone(), project.join("reports")]);
    assert!(values.iter().all(|value| value.starts_with(&project)), "{values:?}");
    // A setting that is no folder is never filled in.
    assert!(!defaults["document-templates"].contains_key("DOCUMENT_TEMPLATES_MAX_PAGES"));
}

/// A project folder a person pointed at on their computer (not a zip or a GitHub copy the app
/// unpacked) gets no folder of the app, as before: its plugins work with the person's settings
/// and the project's own `plugin_env`.
#[tokio::test]
async fn a_project_folder_the_person_pointed_at_gets_no_folders() {
    let rig = rig().await;
    let project = rig
        .project("my-report", &[("weekly-report.yaml", MAIN_RUNS_LINKED_FLOW), ("weekly-pdf.yaml", WEEKLY_PDF_FLOW)]);
    let _lock = crate::plugins::tests::ACTIVE_SNAPSHOT_LOCK.lock().await;
    rig.plugins.service.activate();
    let agent = rig.import(&project, "workflows/weekly-report.yaml");

    let folders = rig.run_folders(&agent);
    crate::plugins::active::publish(None);

    assert!(folders.plugin_env.is_empty(), "{:?}", folders.plugin_env);
    assert!(folders.agent_folder.is_none());
    assert!(!project.join("reports").exists());
    assert!(!rig.home.path().join("app-data").join(crate::agent_files::AGENT_FILES_DIR_NAME).exists());
}

/// A file the person gave the agent before its workspace became the project folder, as a run's
/// input: stored as `uploads/<name>` of the agent's own workspace. Returns its reference.
async fn give_file(rig: &Rig, agent: &Agent, name: &str, text: &str) -> String {
    let chosen = rig.home.path().join(name);
    std::fs::write(&chosen, text).unwrap();
    let abilities = crate::agent_files::FileAbilities { reads_files: true, sees_pictures: false, makes_files: true };
    let stored = rig
        .files
        .store_run_input_file(&crate::agent_files::FileScope::agent(&agent.id), abilities, chosen)
        .await
        .unwrap();
    stored.value.reference.unwrap()
}

/// What `reference` of the agent's own files holds, read as a run reads it.
async fn read_given(rig: &Rig, agent: &Agent, reference: &str) -> String {
    let scope = crate::agent_files::FileScope::agent(&agent.id);
    let found = rig.files.attached_files(&scope, &[reference.to_owned()]).await.unwrap();
    let view = rig.files.view(&scope).unwrap();
    let path = graphrt_files::WorkspacePath::parse(&found[0].path).unwrap();
    String::from_utf8(view.read(&path, 0, 1024).await.unwrap()).unwrap()
}

/// An agent whose workspace holds only the files a person gave a run (`uploads/`), for example
/// from before its project used `document-templates`: the files move to `uploads/` of the
/// project copy under the same names, the workspace becomes the project folder and the plugin
/// gets its folders. The saved reference still reads the same file.
#[tokio::test]
async fn files_given_before_the_project_folder_was_linked_move_into_it() {
    let rig = rig().await;
    let project =
        rig.unpacked_project(&[("weekly-report.yaml", MAIN_RUNS_LINKED_FLOW), ("weekly-pdf.yaml", WEEKLY_PDF_FLOW)]);
    let _lock = crate::plugins::tests::ACTIVE_SNAPSHOT_LOCK.lock().await;
    rig.plugins.service.activate();
    let agent = rig.import(&project, "workflows/weekly-report.yaml");
    let reference = give_file(&rig, &agent, "brief.txt", "the brief of week 52").await;
    assert_eq!(reference, "workspace:uploads/brief.txt");

    let folders = rig.run_folders(&agent);
    crate::plugins::active::publish(None);

    assert_eq!(folder_values(&folders.plugin_env.defaults), [project.clone(), project.join("reports")]);
    assert_eq!(rig.files.agent_folder(&agent.id).unwrap(), project);
    assert_eq!(std::fs::read_to_string(project.join("uploads/brief.txt")).unwrap(), "the brief of week 52");
    assert_eq!(read_given(&rig, &agent, &reference).await, "the brief of week 52");
}

/// While a run of the agent is working, its given files stay where they are: no folder for the
/// plugin this time (as before), nothing moved, and the next run moves them.
#[tokio::test]
async fn files_given_before_stay_while_a_run_of_the_agent_is_going() {
    let rig = rig().await;
    let project =
        rig.unpacked_project(&[("weekly-report.yaml", MAIN_RUNS_LINKED_FLOW), ("weekly-pdf.yaml", WEEKLY_PDF_FLOW)]);
    let _lock = crate::plugins::tests::ACTIVE_SNAPSHOT_LOCK.lock().await;
    rig.plugins.service.activate();
    let agent = rig.import(&project, "workflows/weekly-report.yaml");
    let reference = give_file(&rig, &agent, "brief.txt", "the brief of week 52").await;
    let going = rig.harness.db.insert_run(&agent.id, agent.current_version, RunTrigger::Test).unwrap();

    let folders = rig.run_folders(&agent);
    assert!(folders.plugin_env.defaults.is_empty(), "{:?}", folders.plugin_env.defaults);
    assert!(!project.join("uploads").exists());
    assert_eq!(read_given(&rig, &agent, &reference).await, "the brief of week 52");

    // The run ended (paused, waiting for an answer): the next run moves the files.
    rig.harness.db.mark_run_paused(&going.id, "{}", &json!([])).unwrap();
    let folders = rig.run_folders(&agent);
    crate::plugins::active::publish(None);
    assert_eq!(folder_values(&folders.plugin_env.defaults), [project.clone(), project.join("reports")]);
    assert_eq!(read_given(&rig, &agent, &reference).await, "the brief of week 52");
}
