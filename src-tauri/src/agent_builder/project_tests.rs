//! A build with a scripted model: the agent gets a project folder only when it has something
//! worth a file, and the reply says so. No real model is called.

use std::path::Path;
use std::sync::Arc;

use graphrt_llm::mock::MockModel;

use super::*;

const SIMPLE_ANSWER: &str = include_str!("../../fixtures/flows/simple_answer.yaml");

pub(super) fn report_draft() -> String {
    let folder = Path::new(env!("CARGO_MANIFEST_DIR")).join("src/agent_builder/config_split/fixtures");
    let name = std::fs::read_dir(&folder)
        .unwrap()
        .map(|entry| entry.unwrap().file_name().to_string_lossy().into_owned())
        .filter(|name| name.starts_with("p2-eval2-gpt-5-4-mini-t2-9031cb"))
        .min()
        .unwrap();
    std::fs::read_to_string(folder.join(name)).unwrap()
}

fn builder_replaying(yaml: &str) -> BuilderModel {
    let reply = format!("Agent name: Report\n```yaml\n{yaml}```\n");
    BuilderModel {
        model: Arc::new(MockModel::new(vec![MockModel::text(&reply)])),
        choice: ModelChoice { provider: ModelProvider::Anthropic, name: "claude-haiku-4-5".into() },
        available_providers: vec!["openai".into(), "anthropic".into()],
    }
}

fn reply_of(db: &Database, agent: &Agent) -> String {
    db.list_builder_messages(&agent.id).unwrap().into_iter().find_map(|message| message.explanation).unwrap_or_default()
}

async fn build(db: &Database, yaml: &str, job: &str, data: Option<&Path>) -> Agent {
    let request = BuildRequest { description: job.into(), kind: Some(AgentKind::Task), ..Default::default() };
    build_agent_in(db, &builder_replaying(yaml), request, &|_| {}, data).await.unwrap()
}

/// The catalog with the report plugins (`duckdb`, `excel-csv`...) published for one test, so a
/// report draft is checked as in the app.
pub(super) struct PublishedCatalog {
    _lock: tokio::sync::MutexGuard<'static, ()>,
}

impl PublishedCatalog {
    pub(super) async fn publish() -> Self {
        let lock = crate::plugins::tests::ACTIVE_SNAPSHOT_LOCK.lock().await;
        crate::plugins::active::publish_catalog(Some(Arc::new(crate::plugins::tests::report_catalog())));
        Self { _lock: lock }
    }
}

impl Drop for PublishedCatalog {
    fn drop(&mut self) {
        crate::plugins::active::publish_catalog(None);
    }
}

#[tokio::test]
async fn a_report_agent_is_built_with_a_folder_and_the_reply_names_its_files() {
    let _catalog = PublishedCatalog::publish().await;
    let (db, data) = (Database::open_in_memory().unwrap(), tempfile::tempdir().unwrap());
    let agent = build(&db, &report_draft(), "Make the monthly CRM report from the Excel file", Some(data.path())).await;
    let listed = crate::projects::built::files(&db, &agent.id).unwrap();
    assert!(listed.len() > 3, "{listed:?}");
    let reply = reply_of(&db, &agent);
    assert!(reply.contains("separate files") && reply.contains("Source tab"), "{reply}");
    let first_file =
        listed.iter().find(|file| file.path.starts_with("metrics/") || file.path.starts_with("rules/")).unwrap();
    assert!(reply.contains(&first_file.path) || reply.contains("more"), "{reply}");
    let folder = data.path().join("projects/built").join(&agent.id);
    assert!(folder.join("graphrt.yaml").is_file());
    // A report also has a test for `graphrt eval` and the recipe to run it without the app, written once.
    assert!(folder.join("deploy/README.md").is_file() && folder.join("tests/README.md").is_file());
    let eval = std::fs::read_dir(folder.join("tests"))
        .unwrap()
        .filter_map(Result::ok)
        .any(|entry| entry.file_name().to_string_lossy().ends_with(".eval.yaml"));
    assert!(eval, "a test file for graphrt eval");
    assert!(
        !listed.iter().any(|file| file.path.starts_with("tests/") || file.path.starts_with("deploy/")),
        "{listed:?}"
    );
}

#[tokio::test]
async fn the_reply_is_in_the_language_of_the_job() {
    let _catalog = PublishedCatalog::publish().await;
    let (db, data) = (Database::open_in_memory().unwrap(), tempfile::tempdir().unwrap());
    let agent =
        build(&db, &report_draft(), "Tolong bikin laporan CRM bulanan dari file Excel saya", Some(data.path())).await;
    assert!(reply_of(&db, &agent).contains("Buka tab Sumber"));
}

#[tokio::test]
async fn a_small_agent_has_no_folder_and_no_sentence_about_files() {
    let (db, data) = (Database::open_in_memory().unwrap(), tempfile::tempdir().unwrap());
    let agent = build(&db, SIMPLE_ANSWER, "Answer a question", Some(data.path())).await;
    assert!(crate::projects::built::files(&db, &agent.id).unwrap().is_empty());
    assert!(!reply_of(&db, &agent).contains("Source tab"));
    assert!(!data.path().join("projects").exists());
}

#[tokio::test]
async fn without_a_data_folder_every_agent_is_one_document() {
    let _catalog = PublishedCatalog::publish().await;
    let db = Database::open_in_memory().unwrap();
    let agent = build(&db, &report_draft(), "Make the monthly CRM report from the Excel file", None).await;
    assert!(crate::projects::built::files(&db, &agent.id).unwrap().is_empty());
    assert!(!reply_of(&db, &agent).contains("Source tab"));
}

#[tokio::test]
async fn a_folder_that_cannot_be_made_does_not_fail_the_build() {
    let _catalog = PublishedCatalog::publish().await;
    let (db, data) = (Database::open_in_memory().unwrap(), tempfile::tempdir().unwrap());
    std::fs::write(data.path().join("projects"), "in the way").unwrap();
    let agent = build(&db, &report_draft(), "Make the monthly CRM report from the Excel file", Some(data.path())).await;
    assert!(crate::projects::built::files(&db, &agent.id).unwrap().is_empty());
    assert!(!reply_of(&db, &agent).contains("Source tab"));
}
