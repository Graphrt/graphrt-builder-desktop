//! Tests of the project import on the made-up corner shop project
//! (`fixtures/projects/corner-shop`, copied to a temporary folder for each test).
//! A run of an imported agent end to end: `engine/tests/projects.rs`.

use std::path::{Path, PathBuf};

use super::*;
use crate::plugins::tests::Fixture;

const FIXTURE: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/fixtures/projects/corner-shop");

/// A copy of the corner shop project in a temporary folder.
pub(crate) fn corner_shop() -> (tempfile::TempDir, PathBuf) {
    let parent = tempfile::tempdir().unwrap();
    let root = parent.path().join("corner-shop");
    copy_folder(Path::new(FIXTURE), &root);
    let root = std::fs::canonicalize(root).unwrap();
    (parent, root)
}

fn copy_folder(from: &Path, to: &Path) {
    std::fs::create_dir_all(to).unwrap();
    for entry in std::fs::read_dir(from).unwrap() {
        let entry = entry.unwrap();
        let target = to.join(entry.file_name());
        if entry.file_type().unwrap().is_dir() {
            if entry.file_name() != "__pycache__" {
                copy_folder(&entry.path(), &target);
            }
        } else {
            std::fs::copy(entry.path(), target).unwrap();
        }
    }
}

fn text(path: &Path) -> String {
    path.to_string_lossy().into_owned()
}

const MAIN: &str = "workflows/monthly.yaml";

#[cfg_attr(not(feature = "desktop"), ignore = "project plugins and credential files are refused in Studio builds")]
#[test]
fn inspect_says_what_the_import_makes_and_needs() {
    let (_parent, root) = corner_shop();
    let plugins = Fixture::new();
    let (db, credentials) = (Database::open_in_memory().unwrap(), CredentialStore::in_memory());

    let summary = inspect(&text(&root), None, &plugins.service, &credentials, &db).unwrap();

    assert_eq!(summary.folder_name, "corner-shop");
    assert_eq!(summary.config_file.as_deref(), Some("graphrt.yaml"));
    // `store-total` is run by `monthly`, so only `monthly` is a main workflow.
    assert_eq!(summary.main_choices.iter().map(|choice| choice.file.as_str()).collect::<Vec<_>>(), [MAIN]);
    let main = summary.main.unwrap();
    assert_eq!((main.file.as_str(), main.name.as_deref()), (MAIN, Some("corner-shop-monthly")));
    assert_eq!(summary.sub_workflows, ["store-total"]);
    assert_eq!(summary.prompt_files, ["rules/note.md"]);
    let plugin = &summary.plugins[0];
    assert_eq!(
        (plugin.name.as_str(), plugin.folder.as_str(), plugin.command.as_str(), plugin.used, plugin.approved),
        ("shop_sales", "plugins/shop_sales", "python3", true, false)
    );
    let needs: Vec<(&str, Vec<&str>, bool)> = summary
        .credentials
        .iter()
        .map(|need| (need.id.as_str(), need.env_names.iter().map(String::as_str).collect(), need.ready))
        .collect();
    assert_eq!(needs, [("openai", vec!["OPENAI_API_KEY"], false), ("SHOP_SIGNATURE", vec!["SHOP_SIGNATURE"], false)]);
    let env_file = summary.env_file.unwrap();
    assert_eq!((env_file.path.as_str(), env_file.exists), ("secrets/shop.env", false));
    assert_eq!(summary.problems, Vec::<String>::new());
}

#[test]
fn a_folder_without_config_takes_its_workflow_files() {
    let (_parent, root) = corner_shop();
    std::fs::remove_file(root.join("graphrt.yaml")).unwrap();
    // A second workflow nobody runs: the person picks the main one.
    std::fs::write(root.join("workflows/other.yaml"), "version: '1'\nname: other\ngraph:\n  nodes: []\n").unwrap();
    let plugins = Fixture::new();
    let (db, credentials) = (Database::open_in_memory().unwrap(), CredentialStore::in_memory());

    let summary = inspect(&text(&root), None, &plugins.service, &credentials, &db).unwrap();

    assert_eq!(summary.config_file, None);
    assert_eq!(summary.main, None);
    assert_eq!(
        summary.main_choices.iter().map(|choice| choice.file.as_str()).collect::<Vec<_>>(),
        [MAIN, "workflows/other.yaml"]
    );
    // Without graphrt.yaml there are no plugin folders: the plugin step is not found.
    let picked = inspect(&text(&root), Some(MAIN), &plugins.service, &credentials, &db).unwrap();
    assert!(picked.problems.iter().any(|problem| problem.contains("plugin shop_sales")), "{:?}", picked.problems);
    let error = inspect(&text(&root), Some("workflows/nope.yaml"), &plugins.service, &credentials, &db).unwrap_err();
    assert!(error.to_string().contains("not a workflow of this project"));
}

#[test]
fn problems_are_said_in_plain_words() {
    let plugins = Fixture::new();
    let (db, credentials) = (Database::open_in_memory().unwrap(), CredentialStore::in_memory());
    let empty = tempfile::tempdir().unwrap();
    let error = inspect(&text(empty.path()), None, &plugins.service, &credentials, &db).unwrap_err().to_string();
    assert!(error.contains("this folder has no Graphrt workflow"), "{error}");
    let error = inspect("relative/folder", None, &plugins.service, &credentials, &db).unwrap_err().to_string();
    assert!(error.contains("choose the project folder"), "{error}");

    let (_parent, root) = corner_shop();
    std::fs::remove_file(root.join("rules/note.md")).unwrap();
    let summary = inspect(&text(&root), None, &plugins.service, &credentials, &db).unwrap();
    assert!(summary.problems[0].contains("cannot read prompt file `../rules/note.md`"), "{:?}", summary.problems);

    let (_parent, root) = corner_shop();
    std::fs::remove_file(root.join("workflows/store-total.yaml")).unwrap();
    let summary = inspect(&text(&root), None, &plugins.service, &credentials, &db).unwrap();
    assert!(summary.problems[0].contains("runs the workflow store-total"), "{:?}", summary.problems);

    let (_parent, root) = corner_shop();
    std::fs::write(root.join("graphrt.yaml"), "plugin_dirs: [plugins]\n").unwrap();
    let error = inspect(&text(&root), None, &plugins.service, &credentials, &db).unwrap_err().to_string();
    assert!(error.contains("graphrt.yaml is not a valid project config"), "{error}");

    // A prompt file outside the project folder is not read.
    let (parent, root) = corner_shop();
    std::fs::write(parent.path().join("outside.md"), "secret notes").unwrap();
    let main = std::fs::read_to_string(root.join(MAIN)).unwrap().replace("../rules/note.md", "../../outside.md");
    std::fs::write(root.join(MAIN), main).unwrap();
    let summary = inspect(&text(&root), None, &plugins.service, &credentials, &db).unwrap();
    assert!(summary.problems[0].contains("outside the project folder"), "{:?}", summary.problems);
}

/// The corner shop plugin with a Python environment from the project's own `uv.lock` and `src`
/// (graphrt#239), like real projects declare it.
fn with_environment(root: &Path) {
    let manifest = root.join("plugins/shop_sales/graphrt-plugin.json");
    let edited = std::fs::read_to_string(&manifest).unwrap().replace(
        "\"runtime\": \"process\",",
        "\"runtime\": \"process\",\n  \"environment\": {\"python\": \"3.12.8\", \"lockfile\": \"../../uv.lock\", \"python_path\": [\"../../src\"]},",
    );
    std::fs::write(&manifest, edited).unwrap();
    std::fs::write(root.join("uv.lock"), "version = 1\n").unwrap();
    std::fs::write(root.join("pyproject.toml"), "[project]\nname = \"corner-shop\"\n").unwrap();
    std::fs::create_dir_all(root.join("src/shop/__pycache__")).unwrap();
    std::fs::write(root.join("src/shop/__init__.py"), "TAX = 0.11\n").unwrap();
    std::fs::write(root.join("src/shop/__pycache__/__init__.cpython-312.pyc"), "cache").unwrap();
}

#[cfg_attr(not(feature = "desktop"), ignore = "project plugins and credential files are refused in Studio builds")]
#[test]
fn a_plugin_with_a_python_environment_is_listed_with_it() {
    let (_parent, root) = corner_shop();
    with_environment(&root);
    let plugins = Fixture::new();
    let (db, credentials) = (Database::open_in_memory().unwrap(), CredentialStore::in_memory());

    let summary = inspect(&text(&root), None, &plugins.service, &credentials, &db).unwrap();

    assert_eq!(summary.problems, Vec::<String>::new());
    assert_eq!(summary.plugins[0].environment.as_deref(), Some("python 3.12.8"));
}

#[tokio::test]
async fn the_approval_covers_the_lockfile_and_the_python_path_outside_the_plugin() {
    let (_parent, root) = corner_shop();
    with_environment(&root);
    let plugins = Fixture::new();
    let folder = root.join("plugins/shop_sales");
    plugins.service.link_project_plugin(&folder).await.unwrap();
    assert!(plugins.service.project_plugin_is_current("shop_sales", &folder));

    // A cache Python writes is no change; the project's code is.
    std::fs::write(root.join("src/shop/__pycache__/other.cpython-312.pyc"), "cache").unwrap();
    assert!(plugins.service.project_plugin_is_current("shop_sales", &folder));
    std::fs::write(root.join("src/shop/__init__.py"), "TAX = 0.12\n").unwrap();
    assert!(!plugins.service.project_plugin_is_current("shop_sales", &folder));
    let link = crate::plugins::tests::project_link_of(&plugins, "shop_sales");
    assert_eq!(link.first_change().as_deref(), Some("src/shop/__init__.py"));

    // Approving again takes the new code; then the lockfile changes.
    plugins.service.link_project_plugin(&folder).await.unwrap();
    assert!(plugins.service.project_plugin_is_current("shop_sales", &folder));
    std::fs::write(root.join("uv.lock"), "version = 2\n").unwrap();
    let link = crate::plugins::tests::project_link_of(&plugins, "shop_sales");
    assert_eq!(link.first_change().as_deref(), Some("uv.lock"));
    std::fs::write(root.join("uv.lock"), "version = 1\n").unwrap();
    std::fs::write(root.join("src/shop/new.py"), "").unwrap();
    let link = crate::plugins::tests::project_link_of(&plugins, "shop_sales");
    assert_eq!(link.first_change().as_deref(), Some("src/shop/new.py"));
}

#[cfg_attr(not(feature = "desktop"), ignore = "project plugins and credential files are refused in Studio builds")]
#[test]
fn the_model_of_graphrt_yaml_is_applied_to_every_ai_step() {
    let (_parent, root) = corner_shop();
    let config = std::fs::read_to_string(root.join("graphrt.yaml")).unwrap() + "model: azure-openai/shop-mini\n";
    std::fs::write(root.join("graphrt.yaml"), config).unwrap();
    let plugins = Fixture::new();
    let (db, credentials) = (Database::open_in_memory().unwrap(), CredentialStore::in_memory());

    let summary = inspect(&text(&root), None, &plugins.service, &credentials, &db).unwrap();

    assert_eq!(summary.model_override.as_deref(), Some("azure-openai/shop-mini"));
    assert_eq!(summary.unused_settings, Vec::<String>::new());
    // The credential it needs follows the model.
    assert_eq!(summary.credentials[0].id, "azure-openai");
    let read =
        workflows::read_project(&root, MAIN, None, Some(&(ModelProvider::AzureOpenai, "shop-mini".into()))).unwrap();
    assert!(read.main_yaml.contains("shop-mini"), "{}", read.main_yaml);
    assert!(!read.main_yaml.contains("gpt-5.4-mini"));
}

// Installing the plugin finds `python3`, which Windows runners do not have under that name.
#[cfg_attr(not(feature = "desktop"), ignore = "project plugins and credential files are refused in Studio builds")]
#[cfg(unix)]
#[tokio::test]
async fn import_links_the_plugin_then_makes_the_agent_from_the_folder() {
    let (_parent, root) = corner_shop();
    let plugins = Fixture::new();
    let (db, credentials) = (Database::open_in_memory().unwrap(), CredentialStore::in_memory());

    let error = import(&text(&root), MAIN, &plugins.service, &credentials, &db).unwrap_err().to_string();
    assert!(error.contains("approve and install the plugin shop_sales first"), "{error}");

    let installed = plugins.service.link_project_plugin(&root.join("plugins/shop_sales")).await.unwrap();
    assert_eq!(installed.load_error, None);
    assert!(!installed.trusted);
    assert_eq!(installed.local_path.as_deref(), Some(text(&root.join("plugins/shop_sales")).as_str()));
    let summary = inspect(&text(&root), None, &plugins.service, &credentials, &db).unwrap();
    assert!(summary.plugins[0].approved);

    let agent = import(&text(&root), MAIN, &plugins.service, &credentials, &db).unwrap();

    assert_eq!(agent.name, "Corner shop monthly");
    assert_eq!(agent.description, "Monthly sales note of a made-up corner shop");
    // The rules are read into the agent's workflow (comments taken out), no file reference left.
    assert!(agent.flow_yaml.contains("You write a two sentence sales note"), "{}", agent.flow_yaml);
    assert!(!agent.flow_yaml.contains("note.md"));
    assert!(!agent.flow_yaml.contains("Rules for the monthly note"));
    let project = agent_project(&db, &agent.id).unwrap().unwrap();
    assert_eq!((project.folder, project.main.as_str(), project.folder_exists), (text(&root), MAIN, true));
    let (_, run) = prepare_run(&db, agent.clone()).unwrap();
    let run = run.unwrap();
    assert_eq!(run.linked.iter().map(|(name, _)| name.as_str()).collect::<Vec<_>>(), ["store-total"]);
    assert_eq!(run.workflow_dir, root.join("workflows"));
    assert_eq!(run.run_dir, root);
    assert_eq!(run.budgets.timeout_ms, Some(60_000));
}

// Installing the plugin finds `python3`, which Windows runners do not have under that name.
#[cfg_attr(not(feature = "desktop"), ignore = "project plugins and credential files are refused in Studio builds")]
#[cfg(unix)]
#[tokio::test]
async fn a_changed_file_becomes_a_new_version_before_the_next_run() {
    let (_parent, root) = corner_shop();
    let plugins = Fixture::new();
    let (db, credentials) = (Database::open_in_memory().unwrap(), CredentialStore::in_memory());
    plugins.service.link_project_plugin(&root.join("plugins/shop_sales")).await.unwrap();
    let agent = import(&text(&root), MAIN, &plugins.service, &credentials, &db).unwrap();

    // Nothing changed: same version.
    let (same, _) = prepare_run(&db, agent.clone()).unwrap();
    assert_eq!(same.current_version, agent.current_version);

    std::fs::write(root.join("rules/note.md"), "Write one sentence.\n").unwrap();
    let (updated, run) = prepare_run(&db, agent.clone()).unwrap();
    assert_eq!(updated.current_version, agent.current_version + 1);
    assert!(updated.flow_yaml.contains("Write one sentence."));
    let versions = db.list_agent_versions(&agent.id).unwrap();
    assert!(versions.iter().any(|version| version.change_summary == UPDATED_FROM_FOLDER));
    assert_eq!(run.unwrap().linked.len(), 1);

    // A changed sub workflow too; the version before keeps its own copy.
    let sub = root.join("workflows/store-total.yaml");
    std::fs::write(&sub, std::fs::read_to_string(&sub).unwrap().replace("Sales total of one store", "Store total"))
        .unwrap();
    let (newest, run) = prepare_run(&db, updated.clone()).unwrap();
    assert_eq!(newest.current_version, updated.current_version + 1);
    assert!(run.unwrap().linked[0].1.contains("Store total"));
    let before = run_for_version(&db, &agent.id, updated.current_version).unwrap().unwrap();
    assert!(before.linked[0].1.contains("Sales total of one store"));

    // A gone folder is said plainly.
    std::fs::rename(&root, root.with_file_name("moved")).unwrap();
    let error = prepare_run(&db, newest).unwrap_err().to_string();
    assert!(error.contains("is not on this computer any more"), "{error}");
}

// Installing the plugin finds `python3`, which Windows runners do not have under that name.
#[cfg(unix)]
#[tokio::test]
async fn a_changed_plugin_file_stops_the_plugin_until_it_is_approved_again() {
    let (_parent, root) = corner_shop();
    let plugins = Fixture::new();
    let folder = root.join("plugins/shop_sales");
    plugins.service.link_project_plugin(&folder).await.unwrap();
    assert!(plugins.service.project_plugin_is_current("shop_sales", &folder));

    std::fs::write(folder.join("plugin.py"), "print('changed')\n").unwrap();
    plugins.service.reload();

    assert!(!plugins.service.project_plugin_is_current("shop_sales", &folder));
    let installed = plugins.service.installed("shop_sales").unwrap();
    let load_error = installed.load_error.unwrap();
    assert!(load_error.contains("plugin.py of plugin shop_sales changed since you approved it"), "{load_error}");
    // Approving again (Reload from folder) takes the new files.
    let installed = plugins.service.link_project_plugin(&folder).await.unwrap();
    assert_eq!(installed.load_error, None);
}

#[tokio::test]
async fn a_catalog_plugin_of_the_same_name_is_not_replaced() {
    let plugins = crate::plugins::tests::installed_fixture().await;
    let (_parent, root) = corner_shop();
    let folder = root.join("plugins/fixture-echo");
    std::fs::create_dir_all(&folder).unwrap();
    let manifest = std::fs::read_to_string(root.join("plugins/shop_sales/graphrt-plugin.json"))
        .unwrap()
        .replace("\"name\": \"shop_sales\"", "\"name\": \"fixture-echo\"")
        .replace("shop_sales.month_total", "fixture-echo.month_total");
    std::fs::write(folder.join("graphrt-plugin.json"), manifest).unwrap();
    std::fs::copy(root.join("plugins/shop_sales/plugin.py"), folder.join("plugin.py")).unwrap();

    let error = plugins.service.link_project_plugin(&folder).await.unwrap_err();

    assert!(matches!(error, AppError::Conflict(message) if message.contains("already installed from the catalog")));
}

/// The corner shop's main workflow with an installed echo step and a catalog-only mail step
/// after the note.
fn with_echo_and_mail_steps(root: &Path) {
    let main = std::fs::read_to_string(root.join(MAIN)).unwrap();
    let steps = "    - { id: echo, type: fixture-echo.echo, title: Echo the note, text: \"{{#note.text#}}\" }\n    \
                 - { id: mail, type: fixture-mail.send_mail, title: Mail the note, to: owner@shop.test, body: \
                 \"{{#note.text#}}\" }\n\n    - id: end\n";
    let edges = "- { source: note, target: echo }\n    - { source: echo, target: mail }\n    - { source: mail, \
                 target: end }";
    let edited = main.replacen("    - id: end\n", steps, 1).replace("- { source: note, target: end }", edges);
    std::fs::write(root.join(MAIN), edited).unwrap();
}

#[tokio::test]
async fn a_catalog_plugin_for_a_newer_graphrt_stops_the_import_and_says_so() {
    let plugins = crate::plugins::tests::fixture_with_known_catalog_needing("fixture-mail", "99.0.0").await;
    plugins.service.install("fixture-echo", &crate::plugins::tests::echo_catalog_permissions()).await.unwrap();
    let (_parent, root) = corner_shop();
    with_echo_and_mail_steps(&root);
    let (db, credentials) = (Database::open_in_memory().unwrap(), CredentialStore::in_memory());

    let summary = inspect(&text(&root), None, &plugins.service, &credentials, &db).unwrap();

    let mail = summary.needed_plugins.iter().find(|need| need.name == "fixture-mail").unwrap();
    assert_eq!(mail.state, PluginNeedState::NewerApp);
    assert_eq!(serde_json::to_value(mail).unwrap()["state"], "newerApp");
    assert!(
        summary.problems.iter().any(|problem| problem.contains("fixture-mail, whose catalog version needs a newer")),
        "{:?}",
        summary.problems
    );
}

#[cfg_attr(not(feature = "desktop"), ignore = "project plugins and credential files are refused in Studio builds")]
#[tokio::test]
async fn the_check_lists_every_plugin_the_workflows_need_and_where_it_comes_from() {
    let plugins = crate::plugins::tests::fixture_with_known_catalog().await;
    plugins.service.install("fixture-echo", &crate::plugins::tests::echo_catalog_permissions()).await.unwrap();
    let (_parent, root) = corner_shop();
    with_echo_and_mail_steps(&root);
    let (db, credentials) = (Database::open_in_memory().unwrap(), CredentialStore::in_memory());

    let summary = inspect(&text(&root), None, &plugins.service, &credentials, &db).unwrap();

    let needs: Vec<(&str, &str, PluginNeedState)> = summary
        .needed_plugins
        .iter()
        .map(|need| (need.name.as_str(), need.display_name.as_str(), need.state))
        .collect();
    // The sub workflow's plugin comes after the main workflow's steps.
    assert_eq!(
        needs,
        [
            ("fixture-echo", "Fixture Echo", PluginNeedState::Installed),
            ("fixture-mail", "Fixture Mail", PluginNeedState::Catalog),
            ("shop_sales", "Shop Sales", PluginNeedState::Project),
        ]
    );
    assert_eq!(summary.problems, Vec::<String>::new());
    let json = serde_json::to_value(&summary.needed_plugins[1]).unwrap();
    assert_eq!(json, serde_json::json!({"name": "fixture-mail", "displayName": "Fixture Mail", "state": "catalog"}));

    // A plugin that is nowhere stops the import, as before.
    let main =
        std::fs::read_to_string(root.join(MAIN)).unwrap().replace("fixture-mail.send_mail", "nowhere-tools.send");
    std::fs::write(root.join(MAIN), main).unwrap();
    let summary = inspect(&text(&root), None, &plugins.service, &credentials, &db).unwrap();
    let missing = summary.needed_plugins.iter().find(|need| need.name == "nowhere-tools").unwrap();
    assert_eq!((missing.display_name.as_str(), missing.state), ("Nowhere Tools", PluginNeedState::Missing));
    assert!(
        summary
            .problems
            .iter()
            .any(|problem| problem.contains("the plugin nowhere-tools, which is not in the project")),
        "{:?}",
        summary.problems
    );
}

/// A report's quality checks as `rule-check` steps, like the monthly business review projects
/// written for the graphrt CLI (graphrt 0.10+): the main workflow and the sub workflow it runs.
const REPORT_QC: &str = r#"version: "1"
name: report-qc
graph:
  nodes:
    - id: start
      type: start
      variables:
        - { variable: facts, type: json }
    - id: qc
      type: rule-check
      values: { facts: [start, facts] }
      rules:
        - id: unknown_market
          for_each: facts.markets
          when: item.revenue is number and item.revenue < 0
          severity: error
          section: "{{ item.name }}"
          message: "{{ item.name }} has negative revenue ({{ item.revenue | number(0) }})."
    - id: summary
      type: workflow
      workflow: qc-summary
      inputs: { facts: "{{#start.facts#}}" }
    - id: end
      type: end
      outputs:
        - { variable: passed, value_selector: [qc, passed] }
        - { variable: summary, value_selector: [summary, passed] }
  edges:
    - { source: start, target: qc }
    - { source: qc, target: summary }
    - { source: summary, target: end }
"#;

const SUMMARY_QC: &str = r#"version: "1"
name: qc-summary
graph:
  nodes:
    - id: start
      type: start
      variables:
        - { variable: facts, type: json }
    - id: checks
      type: rule-check
      values: { facts: [start, facts] }
      rules:
        - id: few_orders
          when: facts.orders is number and facts.orders < 30
          message: "Only {{ facts.orders }} orders this month."
    - id: end
      type: end
      outputs:
        - { variable: passed, value_selector: [checks, passed] }
  edges:
    - { source: start, target: checks }
    - { source: checks, target: end }
"#;

/// graphrt Desktop 0.3.1 refused these projects ("unknown node type `rule-check`"): its
/// graphrt was built without the `rule-check` feature. The import check compiles with the
/// registry runs use, so it must know every node kind of the graphrt CLI's workflows.
#[test]
fn a_project_with_rule_check_steps_can_be_imported() {
    let parent = tempfile::tempdir().unwrap();
    let root = parent.path().join("report");
    std::fs::create_dir_all(root.join("workflows")).unwrap();
    std::fs::write(root.join("workflows/mbr.yaml"), REPORT_QC).unwrap();
    std::fs::write(root.join("workflows/qc-summary.yaml"), SUMMARY_QC).unwrap();
    let plugins = Fixture::new();
    let (db, credentials) = (Database::open_in_memory().unwrap(), CredentialStore::in_memory());

    let summary = inspect(&text(&root), None, &plugins.service, &credentials, &db).unwrap();

    assert_eq!(summary.main.map(|main| main.file), Some("workflows/mbr.yaml".to_owned()));
    assert_eq!(summary.sub_workflows, ["qc-summary"]);
    assert_eq!(summary.problems, Vec::<String>::new());
    assert!(crate::flow::has_rule_check_node(), "the app's graphrt runs `rule-check` steps");
}

// Installing the plugin finds `python3`, which Windows runners do not have under that name.
#[cfg_attr(not(feature = "desktop"), ignore = "project plugins and credential files are refused in Studio builds")]
#[cfg(unix)]
#[tokio::test]
async fn a_github_copy_with_an_installed_plugin_or_an_agent_is_kept() {
    use super::github_cleanup::{discard_copy, folders_in_use, DiscardOutcome};
    // The corner shop as a GitHub copy: `<projects>/<copy>/corner-shop`.
    let (parent, root) = corner_shop();
    let projects = parent.path().to_path_buf();
    let plugins = Fixture::new();
    let (db, credentials) = (Database::open_in_memory().unwrap(), CredentialStore::in_memory());
    assert_eq!(folders_in_use(&db, &plugins.service).unwrap(), Vec::<PathBuf>::new());

    // Plugins installed, the import itself not done yet: the plugin reads from the copy.
    plugins.service.link_project_plugin(&root.join("plugins/shop_sales")).await.unwrap();
    let in_use = folders_in_use(&db, &plugins.service).unwrap();
    assert_eq!(in_use, [root.join("plugins/shop_sales")]);
    assert_eq!(discard_copy(&projects, &root, &in_use), DiscardOutcome::InUse);

    let agent = import(&text(&root), MAIN, &plugins.service, &credentials, &db).unwrap();
    let in_use = folders_in_use(&db, &plugins.service).unwrap();
    assert!(in_use.contains(&root), "{in_use:?}");
    assert_eq!(discard_copy(&projects, &root, &in_use), DiscardOutcome::InUse);
    assert!(root.join("graphrt.yaml").is_file());
    assert!(agent_project(&db, &agent.id).unwrap().unwrap().folder_exists);
}
