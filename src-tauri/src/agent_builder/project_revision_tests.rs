//! Chat changes to an agent that has a project folder, with a scripted model: the model still
//! gets and writes one document, and the folder, the summary, the reply and Undo follow
//! file by file. No real model is called.

use std::path::{Path, PathBuf};
use std::sync::Arc;

use graphrt_llm::mock::MockModel;
use serde_json::Value as Json;

use super::project_tests::{report_draft, PublishedCatalog};
use super::*;
use crate::projects::built::{self, FileChange, FileGroup};

fn builder_with(replies: Vec<String>) -> (Arc<MockModel>, BuilderModel) {
    let mock = Arc::new(MockModel::new(replies.iter().map(|reply| MockModel::text(reply)).collect()));
    let builder = BuilderModel {
        model: mock.clone(),
        choice: ModelChoice { provider: ModelProvider::Anthropic, name: "claude-haiku-4-5".into() },
        available_providers: vec!["openai".into(), "anthropic".into()],
    };
    (mock, builder)
}

fn build_reply() -> String {
    format!("Agent name: Report\n```yaml\n{}```\n", report_draft())
}

/// `yaml` with every text equal to `old` replaced by `new` (one file's text, wherever it is).
fn edit_text(yaml: &str, old: &str, new: &str) -> String {
    fn walk(value: &mut Json, old: &str, new: &str) {
        match value {
            Json::String(text) if text == old => *text = new.to_owned(),
            Json::Array(items) => items.iter_mut().for_each(|item| walk(item, old, new)),
            Json::Object(fields) => fields.values_mut().for_each(|item| walk(item, old, new)),
            _ => {}
        }
    }
    let mut document: Json = serde_saphyr::from_str(yaml).unwrap();
    walk(&mut document, old, new);
    serde_saphyr::to_string(&document).unwrap()
}

fn revision_reply(sentence: &str, yaml: &str) -> String {
    format!("{sentence}\n```yaml\n{yaml}```\n")
}

struct Setup {
    db: Database,
    data: tempfile::TempDir,
    agent: Agent,
    mock: Arc<MockModel>,
    builder: BuilderModel,
}

/// A built agent with a project folder, and a model that will answer `revision` next.
async fn built_agent(revision: impl FnOnce(&Database, &Agent) -> String) -> Setup {
    // The revision is written after the build, from the document the build saved.
    let (db, data) = (Database::open_in_memory().unwrap(), tempfile::tempdir().unwrap());
    let (_, first) = builder_with(vec![build_reply()]);
    let request = BuildRequest {
        description: "Make the monthly CRM report from the Excel file".into(),
        kind: Some(AgentKind::Task),
        ..Default::default()
    };
    let agent = build_agent_in(&db, &first, request, &|_| {}, Some(data.path())).await.unwrap();
    assert!(!built::files(&db, &agent.id).unwrap().is_empty(), "the report agent has no files");
    let (mock, builder) = builder_with(vec![revision(&db, &agent)]);
    Setup { db, data, agent, mock, builder }
}

fn file_of(db: &Database, agent: &Agent, group: FileGroup) -> (String, String) {
    let file = built::files(db, &agent.id).unwrap().into_iter().find(|file| file.kind == group).unwrap();
    let text = built::read_file(db, &agent.id, &file.path).unwrap();
    (file.path, text)
}

fn folder_of(setup: &Setup) -> PathBuf {
    setup.data.path().join("projects").join(built::BUILT_PROJECTS_DIR).join(&setup.agent.id)
}

async fn revise(setup: &Setup, instruction: &str) -> RevisionResult {
    revise_agent_with_model(&setup.db, &setup.builder, &setup.agent.id, instruction, &|_| {}).await.unwrap()
}

fn on_disk(setup: &Setup, path: &str) -> String {
    std::fs::read_to_string(folder_of(setup).join(path)).unwrap()
}

fn changed(path: &str, change: FileChange) -> built::ChangedFile {
    built::ChangedFile { path: path.to_owned(), change }
}

#[tokio::test]
async fn a_changed_query_changes_one_file_and_the_folder_follows_at_once() {
    let _catalog = PublishedCatalog::publish().await;
    let mut sql = (String::new(), String::new());
    let setup = built_agent(|db, agent| {
        sql = file_of(db, agent, FileGroup::Sql);
        let new = format!("{}\n-- ordered by revenue", sql.1);
        revision_reply("I changed the query.", &edit_text(&agent.flow_yaml, &sql.1, &new))
    })
    .await;
    let result = revise(&setup, "Change the query so it is ordered by revenue").await;
    assert_eq!(result.changed_files, [changed(&sql.0, FileChange::Changed)], "{result:#?}");
    assert!(result.summary.contains(&format!("Files: {} (changed)", sql.0)), "{}", result.summary);
    assert!(result.explanation.contains(&format!("Files changed: {} (changed)", sql.0)), "{}", result.explanation);
    assert_eq!(result.agent.current_version, 2);
    // The folder says what version 2 says, before any run.
    assert!(on_disk(&setup, &sql.0).contains("-- ordered by revenue"));
    assert!(built::read_file(&setup.db, &setup.agent.id, &sql.0).unwrap().contains("-- ordered by revenue"));
    // A run finds nothing more to do.
    let (run, _) = crate::projects::prepare_run(&setup.db, setup.db.get_agent(&setup.agent.id).unwrap()).unwrap();
    assert_eq!(run.current_version, 2);
}

#[tokio::test]
async fn a_changed_instruction_changes_exactly_one_rules_file() {
    let _catalog = PublishedCatalog::publish().await;
    let mut rule = (String::new(), String::new());
    let setup = built_agent(|db, agent| {
        rule = file_of(db, agent, FileGroup::Rules);
        let new = format!("{} Never use a semicolon.", rule.1);
        revision_reply("I added the style rule.", &edit_text(&agent.flow_yaml, &rule.1, &new))
    })
    .await;
    let result = revise(&setup, "No semicolons in the text").await;
    // The ban is also a check of the report step (`revise.checks.forbid`), so the workflow changes too.
    assert_eq!(result.changed_files.len(), 2, "{result:#?}");
    assert!(result.changed_files.contains(&changed(&rule.0, FileChange::Changed)), "{result:#?}");
    assert!(rule.0.starts_with("rules/"));
    assert!(on_disk(&setup, &rule.0).contains("Never use a semicolon."));
    assert!(result.changed_step_ids.len() <= 2);
}

#[tokio::test]
async fn a_reply_that_names_the_wrong_file_is_corrected_to_the_files_that_changed() {
    let _catalog = PublishedCatalog::publish().await;
    let mut names = (String::new(), String::new());
    let setup = built_agent(|db, agent| {
        let sql = file_of(db, agent, FileGroup::Sql);
        let rule = file_of(db, agent, FileGroup::Rules);
        names = (sql.0.clone(), rule.0.clone());
        let new = format!("{} Never use a semicolon.", rule.1);
        // The model says it changed the SQL file; it changed the instructions.
        revision_reply(&format!("I rewrote the query in {}. Done.", sql.0), &edit_text(&agent.flow_yaml, &rule.1, &new))
    })
    .await;
    let result = revise(&setup, "No semicolons in the text").await;
    assert!(!result.explanation.contains(&format!("I rewrote the query in {}", names.0)), "{}", result.explanation);
    assert!(result.explanation.contains(&format!("{} (changed)", names.1)), "{}", result.explanation);
}

#[tokio::test]
async fn undo_and_redo_bring_the_files_back_and_forth() {
    let _catalog = PublishedCatalog::publish().await;
    let mut sql = (String::new(), String::new());
    let setup = built_agent(|db, agent| {
        sql = file_of(db, agent, FileGroup::Sql);
        revision_reply("Changed.", &edit_text(&agent.flow_yaml, &sql.1, &format!("{}\n-- v2", sql.1)))
    })
    .await;
    revise(&setup, "Change the query").await;
    assert!(on_disk(&setup, &sql.0).contains("-- v2"));
    // Undo: the version before the change is saved again, and the folder follows.
    let undone = setup.db.restore_agent_version(&setup.agent.id, 1).unwrap();
    assert_eq!(built::sync_after_save(&setup.db, &undone), built::Sync::Written);
    assert_eq!(on_disk(&setup, &sql.0), sql.1);
    assert_eq!(built::read_file(&setup.db, &setup.agent.id, &sql.0).unwrap(), sql.1);
    // Redo.
    let redone = setup.db.restore_agent_version(&setup.agent.id, 2).unwrap();
    assert_eq!(built::sync_after_save(&setup.db, &redone), built::Sync::Written);
    assert!(on_disk(&setup, &sql.0).contains("-- v2"));
    let (run, _) = crate::projects::prepare_run(&setup.db, setup.db.get_agent(&setup.agent.id).unwrap()).unwrap();
    assert_eq!(run.current_version, redone.current_version, "a run adds no version");
}

#[tokio::test]
async fn a_file_edited_while_a_change_was_made_is_not_overwritten() {
    let _catalog = PublishedCatalog::publish().await;
    let mut sql = (String::new(), String::new());
    let setup = built_agent(|db, agent| {
        sql = file_of(db, agent, FileGroup::Sql);
        revision_reply("Changed.", &edit_text(&agent.flow_yaml, &sql.1, &format!("{}\n-- from the chat", sql.1)))
    })
    .await;
    // The person edits the file on disk after the document was read and before it is written:
    // the same moment `sync_after_save` runs, so it is tested there.
    let saved = setup
        .db
        .update_agent_flow(
            &setup.agent.id,
            &edit_text(&setup.agent.flow_yaml, &sql.1, &format!("{}\n-- from the chat", sql.1)),
            "Changed",
        )
        .unwrap();
    let mine = format!("{}\n-- by hand\n", sql.1);
    std::fs::write(folder_of(&setup).join(&sql.0), &mine).unwrap();
    assert_eq!(built::sync_after_save(&setup.db, &saved), built::Sync::Conflict);
    assert_eq!(on_disk(&setup, &sql.0), mine, "the person's edit was overwritten");
    // The edit is the next version when the agent runs.
    let (run, _) = crate::projects::prepare_run(&setup.db, saved).unwrap();
    assert_eq!(run.current_version, 3);
    assert!(run.flow_yaml.contains("-- by hand"));
}

#[tokio::test]
async fn a_hand_edit_is_read_before_a_change_starts_from_it() {
    let _catalog = PublishedCatalog::publish().await;
    let mut rule = (String::new(), String::new());
    let setup = built_agent(|db, agent| {
        rule = file_of(db, agent, FileGroup::Rules);
        revision_reply("Changed.", &edit_text(&agent.flow_yaml, &rule.1, &format!("{} More.", rule.1)))
    })
    .await;
    let sql = file_of(&setup.db, &setup.agent, FileGroup::Sql);
    std::fs::write(folder_of(&setup).join(&sql.0), format!("{}\n-- hand edit marker\n", sql.1)).unwrap();
    let result = revise(&setup, "Add a sentence to the instructions").await;
    // The model was shown the hand edit, and it became a version of its own first.
    let shown = setup.mock.requests().last().unwrap().messages.iter().map(|m| m.text()).collect::<String>();
    assert!(shown.contains("-- hand edit marker"), "the model did not see the file as the person left it");
    assert!(result.agent.current_version >= 3, "{}", result.agent.current_version);
}

#[tokio::test]
async fn a_project_too_large_for_the_model_is_changed_in_its_files() {
    let _catalog = PublishedCatalog::publish().await;
    let setup = built_agent(|_, agent| revision_reply("x", &agent.flow_yaml)).await;
    let mut document: Json = serde_saphyr::from_str(&setup.agent.flow_yaml).unwrap();
    document["description"] = Json::String("x".repeat(built::MAX_CHAT_DOCUMENT_BYTES + 10));
    let big = serde_saphyr::to_string(&document).unwrap();
    setup.db.update_agent_flow(&setup.agent.id, &big, "Big").unwrap();
    let calls_before = setup.mock.requests().len();
    let result = revise(&setup, "Change the query so it is ordered by revenue").await;
    assert_eq!(setup.mock.requests().len(), calls_before, "the model was called for a project that is too large");
    assert!(result.explanation.contains("larger than I can read in one go"), "{}", result.explanation);
    assert!(result.explanation.contains(&setup.agent.id), "the folder is named: {}", result.explanation);
    assert!(result.changed_files.is_empty());
}

/// What the model is told is the same whether the agent has a folder or not.
#[tokio::test]
async fn the_prompt_to_the_model_is_the_same_with_and_without_a_folder() {
    let _catalog = PublishedCatalog::publish().await;
    let request = |data: Option<&Path>| {
        let db = Database::open_in_memory().unwrap();
        let data = data.map(Path::to_path_buf);
        async move {
            let (_, first) = builder_with(vec![build_reply()]);
            let job = BuildRequest {
                description: "Make the monthly CRM report from the Excel file".into(),
                kind: Some(AgentKind::Task),
                ..Default::default()
            };
            let agent = build_agent_in(&db, &first, job, &|_| {}, data.as_deref()).await.unwrap();
            let (mock, builder) =
                builder_with(vec![revision_reply("Same.", &agent.flow_yaml.replacen("title: ", "title: A ", 1))]);
            let _ = revise_agent_with_model(&db, &builder, &agent.id, "Rename the first step", &|_| {}).await;
            let requests = mock.requests();
            let asked = requests.first().expect("the model was asked");
            (asked.messages.iter().map(|message| message.text()).collect::<Vec<_>>(), agent.flow_yaml)
        }
    };
    let data = tempfile::tempdir().unwrap();
    let (with_folder, flow_with) = request(Some(data.path())).await;
    let (without, flow_without) = request(None).await;
    assert_eq!(flow_with, flow_without);
    for (left, right) in with_folder.iter().zip(&without) {
        if let Some(at) = left.chars().zip(right.chars()).position(|(a, b)| a != b) {
            let from = at.saturating_sub(80);
            println!(
                "DIFF at {at}: {:?} | {:?}",
                left.chars().skip(from).take(200).collect::<String>(),
                right.chars().skip(from).take(200).collect::<String>()
            );
        }
    }
    assert_eq!(with_folder, without, "the builder's prompt depends on the project folder");
}

#[tokio::test]
async fn an_agent_that_is_one_document_changes_as_before() {
    let db = Database::open_in_memory().unwrap();
    let simple = include_str!("../../fixtures/flows/simple_answer.yaml");
    let (_, first) = builder_with(vec![format!("Agent name: Small\n```yaml\n{simple}```\n")]);
    let request =
        BuildRequest { description: "Answer a question".into(), kind: Some(AgentKind::Task), ..Default::default() };
    let data = tempfile::tempdir().unwrap();
    let agent = build_agent_in(&db, &first, request, &|_| {}, Some(data.path())).await.unwrap();
    let changed_flow = simple.replace("title: Answer the question", "title: Reply");
    let (_, builder) = builder_with(vec![revision_reply("Retitled.", &changed_flow)]);
    let result = revise_agent_with_model(&db, &builder, &agent.id, "Retitle the step", &|_| {}).await.unwrap();
    assert!(result.changed_files.is_empty());
    assert!(!result.explanation.contains("Files changed"), "{}", result.explanation);
    assert!(!result.summary.contains("Files:"), "{}", result.summary);
}

// ---- an imported project the person let the builder change ----

use crate::projects::write_back::{self, tests as shop};

/// A change typed in the chat: the request and the reply are saved to the chat, as the app does.
async fn chat(db: &Database, builder: &BuilderModel, agent_id: &str, instruction: &str) -> AppResult<RevisionResult> {
    let revision = revise_agent_with_model(db, builder, agent_id, instruction, &|_| {});
    stoppable_revision_with_history(db, agent_id, instruction, revision).await
}

async fn imported_revision(
    allowed: bool,
) -> (Database, tempfile::TempDir, PathBuf, Agent, Arc<MockModel>, BuilderModel) {
    let db = Database::open_in_memory().unwrap();
    let (keep, root, agent) = shop::imported(&db);
    if allowed {
        write_back::set_allowed(&db, &agent.id, true).unwrap();
    }
    let new = edit_text(&agent.flow_yaml, shop::TOTALS, &format!("{}-- by store\n", shop::TOTALS));
    let (mock, builder) = builder_with(vec![
        revision_reply("I changed the query.", &new),
        revision_reply("I changed the query again.", &new.replace("by store", "by day")),
    ]);
    (db, keep, root, agent, mock, builder)
}

#[tokio::test]
async fn a_chat_change_is_written_to_an_imported_projects_files_when_the_person_allowed_it() {
    let _catalog = PublishedCatalog::publish().await;
    let (db, _keep, root, agent, _mock, builder) = imported_revision(true).await;
    let result = revise_agent_with_model(&db, &builder, &agent.id, "Add a comment about stores to the query", &|_| {})
        .await
        .unwrap();
    assert_eq!(result.changed_files, [changed(shop::SQL, FileChange::Changed)], "{result:#?}");
    assert!(std::fs::read_to_string(root.join(shop::SQL)).unwrap().contains("-- by store"));
    let workflow = std::fs::read_to_string(root.join(shop::MAIN)).unwrap();
    assert!(workflow.starts_with("# the shop's own comment"), "the workflow file was rewritten");
    assert!(result.explanation.contains(&format!("Files changed: {} (changed)", shop::SQL)), "{}", result.explanation);
    assert!(!result.explanation.contains("saved in the app only"), "{}", result.explanation);
    let (run, _) = crate::projects::prepare_run(&db, db.get_agent(&agent.id).unwrap()).unwrap();
    assert_eq!(run.current_version, 2);
}

#[tokio::test]
async fn without_the_tick_a_chat_change_stays_in_the_app_and_the_reply_says_so_once() {
    let _catalog = PublishedCatalog::publish().await;
    let (db, _keep, root, agent, _mock, builder) = imported_revision(false).await;
    let first = chat(&db, &builder, &agent.id, "Add a comment about stores to the query").await.unwrap();
    assert!(first.changed_files.is_empty());
    assert_eq!(std::fs::read_to_string(root.join(shop::SQL)).unwrap(), shop::TOTALS, "the person's folder was changed");
    assert!(first.explanation.contains("saved in the app only"), "{}", first.explanation);
    assert!(first.agent.flow_yaml.contains("-- by store"));
    // The app keeps the change until a file of the folder changes.
    let (run, _) = crate::projects::prepare_run(&db, db.get_agent(&agent.id).unwrap()).unwrap();
    assert_eq!(run.current_version, 2);
    let second = chat(&db, &builder, &agent.id, "Make the comment say by day").await.unwrap();
    assert!(!second.explanation.contains("saved in the app only"), "said again: {}", second.explanation);
}

// ---- "split it into files" for an agent made as one document ----

use crate::credentials::CredentialStore;

async fn say(db: &Database, data: &Path, agent_id: &str, message: &str) -> RevisionResult {
    // No model is set up: these requests never need one.
    revise_agent_from_chat(
        db,
        &CredentialStore::in_memory(),
        agent_id,
        message,
        RequestOrigin::Typed,
        &|_| {},
        Some(data),
    )
    .await
    .unwrap()
}

#[tokio::test]
async fn an_agent_that_is_one_document_is_split_into_files_and_put_back_by_saying_so() {
    let (db, data) = (Database::open_in_memory().unwrap(), tempfile::tempdir().unwrap());
    let agent = db
        .create_agent(crate::storage::models::NewAgent {
            name: "Old report".into(),
            kind: AgentKind::Task,
            description: String::new(),
            flow_yaml: report_draft(),
        })
        .unwrap();
    let split = say(&db, data.path(), &agent.id, "split it into files").await;
    assert!(
        split.explanation.starts_with("Done.") && split.explanation.contains("Source tab"),
        "{}",
        split.explanation
    );
    assert!(!split.changed_files.is_empty() && split.changed_files.iter().all(|file| file.change == FileChange::Added));
    // No model, no new version, the same document, and the files are there.
    assert_eq!(split.agent.current_version, 1);
    assert_eq!(db.get_agent(&agent.id).unwrap().flow_yaml, agent.flow_yaml);
    assert!(!built::files(&db, &agent.id).unwrap().is_empty());
    assert!(!edit_lock::is_builder_editing(&agent.id), "the agent was left locked");
    // The exchange is in the chat.
    assert_eq!(db.list_builder_messages(&agent.id).unwrap().len(), 2);
    // Saying it again changes nothing.
    assert!(say(&db, data.path(), &agent.id, "split it into files")
        .await
        .explanation
        .contains("already has its files"));
    // And back.
    let back = say(&db, data.path(), &agent.id, "put it back in one document").await;
    assert!(back.explanation.contains("one document again"), "{}", back.explanation);
    assert!(built::files(&db, &agent.id).unwrap().is_empty());
    assert!(!data.path().join("projects/built").join(&agent.id).exists());
    assert_eq!(db.get_agent(&agent.id).unwrap().flow_yaml, agent.flow_yaml);
}

#[tokio::test]
async fn the_request_is_answered_in_the_language_it_is_written_in_and_small_agents_stay_whole() {
    let (db, data) = (Database::open_in_memory().unwrap(), tempfile::tempdir().unwrap());
    let small = db
        .create_agent(crate::storage::models::NewAgent {
            name: "Greeter".into(),
            kind: AgentKind::Task,
            description: String::new(),
            flow_yaml: include_str!("../../fixtures/flows/simple_answer.yaml").to_owned(),
        })
        .unwrap();
    let answer = say(&db, data.path(), &small.id, "tolong pecah SQL dan instruksinya jadi berkas dong").await;
    assert!(answer.explanation.contains("tetap satu dokumen"), "{}", answer.explanation);
    assert!(built::files(&db, &small.id).unwrap().is_empty());
    assert!(!data.path().join("projects").exists());
    let report = db
        .create_agent(crate::storage::models::NewAgent {
            name: "Laporan".into(),
            kind: AgentKind::Task,
            description: String::new(),
            flow_yaml: report_draft(),
        })
        .unwrap();
    let done = say(&db, data.path(), &report.id, "tolong pecah SQL dan instruksinya jadi berkas dong").await;
    assert!(done.explanation.contains("Buka tab Sumber"), "{}", done.explanation);
}
