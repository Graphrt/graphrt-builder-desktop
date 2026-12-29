use std::path::PathBuf;
use std::sync::Arc;

use graphrt_llm::mock::MockModel;

use super::*;
use crate::agent_builder::BuilderModel;
use crate::storage::models::{AgentKind, NewAgent};

const SIMPLE_ANSWER: &str = include_str!("../../../fixtures/flows/simple_answer.yaml");

fn fixture(name: &str) -> String {
    format!("{}/fixtures/agent-files/{name}", env!("CARGO_MANIFEST_DIR"))
}

/// A file in a folder of its own, removed with the guard.
struct TempFile {
    folder: PathBuf,
    path: String,
}

impl TempFile {
    fn new(name: &str, bytes: &[u8]) -> Self {
        let folder = std::env::temp_dir().join(format!("graphrt-chat-files-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&folder).unwrap();
        let path = folder.join(name);
        std::fs::write(&path, bytes).unwrap();
        Self { path: path.to_string_lossy().into_owned(), folder }
    }
}

impl Drop for TempFile {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.folder);
    }
}

fn model(provider: ModelProvider, name: &str) -> ModelChoice {
    ModelChoice { provider, name: name.into() }
}

fn seeing() -> ModelChoice {
    model(ModelProvider::Anthropic, "claude-haiku-4-5")
}

fn blind() -> ModelChoice {
    model(ModelProvider::Openai, "gpt-3.5-turbo")
}

fn paths(items: &[&str]) -> ChatAttachments {
    ChatAttachments { paths: items.iter().map(|item| (*item).to_owned()).collect(), pasted_pictures: Vec::new() }
}

fn pasted(name: &str, bytes: &[u8]) -> PastedPicture {
    PastedPicture { name: name.into(), data_base64: base64::engine::general_purpose::STANDARD.encode(bytes) }
}

#[test]
fn models_that_look_at_pictures_are_told_apart_from_those_that_do_not() {
    assert!(model_sees_pictures(&model(ModelProvider::Openai, "gpt-4o-mini")));
    assert!(model_sees_pictures(&model(ModelProvider::Openai, "gpt-4.1")));
    assert!(model_sees_pictures(&model(ModelProvider::Openai, "gpt-5.4-mini")));
    assert!(model_sees_pictures(&model(ModelProvider::Openai, "gpt-6-luna")));
    assert!(!model_sees_pictures(&model(ModelProvider::Openai, "o3")), "shut down");
    assert!(model_sees_pictures(&model(ModelProvider::AzureOpenai, "o3")), "Azure keeps its own dates");
    assert!(model_sees_pictures(&model(ModelProvider::Anthropic, "claude-sonnet-5-5")));
    assert!(model_sees_pictures(&model(ModelProvider::Gemini, "gemini-2.5-flash")));
    assert!(model_sees_pictures(&model(ModelProvider::Bedrock, "anthropic.claude-3-haiku")));
    assert!(!model_sees_pictures(&model(ModelProvider::Openai, "gpt-3.5-turbo")));
    assert!(model_sees_pictures(&model(ModelProvider::Deepseek, "deepseek-flash")));
    assert!(model_sees_pictures(&model(ModelProvider::Deepseek, "deepseek-v4-flash-vision-exp")));
    assert!(!model_sees_pictures(&model(ModelProvider::Deepseek, "deepseek-v4-pro")), "no Vision on DeepSeek's page");
    assert!(!model_sees_pictures(&model(ModelProvider::Ollama, "llama3")));
    assert!(!model_sees_pictures(&model(ModelProvider::ClaudeCodeCli, "claude")));
}

#[tokio::test]
async fn a_picture_is_cleaned_and_gets_a_thumbnail() {
    let outcomes = inspect(&paths(&[&fixture("photo-with-gps.jpg")]), 0, &seeing()).await;
    assert_eq!(outcomes.len(), 1);
    assert_eq!(outcomes[0].name, "photo-with-gps.jpg");
    assert_eq!(outcomes[0].kind, Some(ChatAttachmentKind::Picture));
    assert_eq!(outcomes[0].problem, None);
    assert!(outcomes[0].thumbnail.as_deref().is_some_and(|url| url.starts_with("data:image/jpeg;base64,")));
}

#[tokio::test]
async fn a_picture_for_a_model_that_cannot_look_at_it_is_refused_naming_the_model() {
    let outcomes = inspect(&paths(&[&fixture("logo.png")]), 0, &blind()).await;
    assert_eq!(outcomes[0].problem, Some(ChatFileProblem::ModelSeesNoPictures));
    assert_eq!(outcomes[0].model.as_deref(), Some("gpt-3.5-turbo"));
}

#[tokio::test]
async fn files_that_cannot_be_used_say_why() {
    let empty = TempFile::new("empty.txt", b"");
    let old_excel = TempFile::new("sheet.xls", b"not really excel");
    let program = TempFile::new("run.sh", b"#!/bin/sh\necho hi\n");
    let blank = TempFile::new("blank.txt", b"   \n  ");
    let folder = std::env::temp_dir().to_string_lossy().into_owned();
    let outcomes = inspect(
        &paths(&[
            &empty.path,
            &old_excel.path,
            &program.path,
            &blank.path,
            &folder,
            "/no/such/file.pdf",
            "relative.pdf",
        ]),
        0,
        &seeing(),
    )
    .await;
    let problems: Vec<_> = outcomes.iter().map(|outcome| outcome.problem).collect();
    assert_eq!(
        problems,
        vec![
            Some(ChatFileProblem::Empty),
            Some(ChatFileProblem::UnsupportedKind),
            Some(ChatFileProblem::UnsupportedKind),
            Some(ChatFileProblem::NoReadableText),
            Some(ChatFileProblem::NotAFile),
            Some(ChatFileProblem::NotAFile),
            Some(ChatFileProblem::NotAFile),
        ]
    );
}

#[tokio::test]
async fn a_text_document_is_accepted_with_its_size() {
    let notes = TempFile::new("meeting notes.txt", b"Agenda: discuss the price list.");
    let outcomes = inspect(&paths(&[&notes.path]), 0, &blind()).await;
    assert_eq!(outcomes[0].problem, None);
    assert_eq!(outcomes[0].kind, Some(ChatAttachmentKind::Document));
    assert_eq!(outcomes[0].size_bytes, 31);
    assert_eq!(outcomes[0].thumbnail, None, "documents have no thumbnail; a blind model still takes them");
}

#[tokio::test]
async fn a_pasted_picture_is_checked_like_a_chosen_one() {
    let logo = std::fs::read(fixture("logo.png")).unwrap();
    let attachments = ChatAttachments {
        paths: Vec::new(),
        pasted_pictures: vec![
            pasted("Pasted picture.png", &logo),
            pasted("../../etc/passwd.png", b"not a picture"),
            PastedPicture { name: "x.png".into(), data_base64: "!!!not base64!!!".into() },
            pasted("empty.png", b""),
        ],
    };
    let outcomes = inspect(&attachments, 0, &seeing()).await;
    assert_eq!(outcomes[0].problem, None);
    assert_eq!(outcomes[0].kind, Some(ChatAttachmentKind::Picture));
    assert_eq!(outcomes[1].name, "passwd.png", "only the last part of a name is used");
    assert_eq!(outcomes[1].problem, Some(ChatFileProblem::UnsupportedKind));
    assert_eq!(outcomes[2].problem, Some(ChatFileProblem::UnsupportedPicture));
    assert_eq!(outcomes[3].problem, Some(ChatFileProblem::Empty));
}

#[test]
fn a_huge_pasted_payload_is_refused_before_it_is_decoded() {
    let huge = PastedPicture { name: "big.png".into(), data_base64: "A".repeat(40 * 1024 * 1024) };
    assert_eq!(decode_pasted(&huge), Err(ChatFileProblem::TooLarge));
}

#[tokio::test]
async fn a_message_takes_a_limited_number_of_files_and_pictures() {
    let logo = std::fs::read(fixture("logo.png")).unwrap();
    let attachments = ChatAttachments {
        paths: Vec::new(),
        pasted_pictures: (0..5).map(|index| pasted(&format!("shot {index}.png"), &logo)).collect(),
    };
    let outcomes = inspect(&attachments, 0, &seeing()).await;
    let problems: Vec<_> = outcomes.iter().map(|outcome| outcome.problem).collect();
    assert_eq!(&problems[..4], &[None; 4]);
    assert_eq!(problems[4], Some(ChatFileProblem::TooManyPictures));

    let crowded = inspect(&attachments, MAX_FILES_PER_MESSAGE - 1, &seeing()).await;
    assert_eq!(crowded[0].problem, None, "one place was left");
    assert_eq!(crowded[1].problem, Some(ChatFileProblem::TooMany));
}

#[test]
fn a_document_is_knowledge_only_when_the_job_or_the_name_says_so() {
    assert_eq!(document_role("Answer customer questions from our documents", "/a/notes.pdf"), FileRole::Knowledge);
    assert_eq!(document_role("Add the new prices", "/a/pricelist.pdf"), FileRole::Knowledge);
    assert_eq!(document_role("Write in the style of this", "/a/cv.pdf"), FileRole::Context);
    assert_eq!(
        document_role("Make the message shorter", "/a/notes.txt"),
        FileRole::Context,
        "unclear: background only"
    );
    assert_eq!(
        document_role("Make the message shorter", "/a/sales.xlsx"),
        FileRole::Context,
        "a sheet is background, not an example"
    );
}

#[tokio::test]
async fn files_are_prepared_as_background_text_pictures_and_knowledge_names() {
    let cv = TempFile::new("cv.txt", b"Ani Wijaya. Email ani@example.org. Wrote catering menus for 6 years.");
    let prices = TempFile::new("pricelist.txt", b"Nasi box 25000. Snack box 15000.");
    let attachments = ChatAttachments {
        paths: vec![cv.path.clone(), prices.path.clone(), fixture("logo.png")],
        pasted_pictures: Vec::new(),
    };
    let prepared = prepare(&attachments, "Cafe offers\nAdd a greeting", &seeing()).await.unwrap();
    assert_eq!(prepared.background_names, ["cv.txt"]);
    assert_eq!(prepared.knowledge_names, ["pricelist.txt"]);
    assert_eq!(prepared.knowledge_paths, std::slice::from_ref(&prices.path));
    assert_eq!(prepared.extras.pictures.len(), 1);
    assert!(prepared.extras.pictures[0].starts_with("data:image/png;base64,"));
    let note = prepared.extras.note().unwrap();
    assert!(note.contains("File cv.txt"), "{note}");
    assert!(!note.contains("ani@example.org"), "personal details are masked: {note}");
    assert!(!note.contains("Nasi box"), "knowledge text is never put in the request: {note}");
    let names: Vec<_> = prepared.notes.iter().map(|note| (note.name.as_str(), note.kind)).collect();
    assert_eq!(
        names,
        [
            ("cv.txt", ChatAttachmentKind::Document),
            ("pricelist.txt", ChatAttachmentKind::Document),
            ("logo.png", ChatAttachmentKind::Picture)
        ]
    );
}

#[tokio::test]
async fn a_picture_for_a_blind_model_stops_before_anything_is_sent() {
    let error = prepare(&paths(&[&fixture("logo.png")]), "Add a greeting", &blind()).await.unwrap_err().to_string();
    assert!(error.contains("logo.png"), "{error}");
    assert!(error.contains("gpt-3.5-turbo"), "names the model: {error}");
    assert!(error.contains("does not look at pictures"), "{error}");
}

#[tokio::test]
async fn too_many_background_files_are_refused_with_the_limit() {
    let files: Vec<TempFile> = (0..7).map(|index| TempFile::new(&format!("note {index}.txt"), b"Some text")).collect();
    let list: Vec<&str> = files.iter().map(|file| file.path.as_str()).collect();
    let error = prepare(&paths(&list), "Make it shorter", &seeing()).await.unwrap_err().to_string();
    assert!(error.contains("at most 6 files"), "{error}");
}

#[test]
fn the_reply_names_what_each_document_was_used_for() {
    let prepared = PreparedFiles {
        background_names: vec!["cv.pdf".into()],
        knowledge_names: vec!["prices.xlsx".into(), "faq.pdf".into()],
        ..PreparedFiles::default()
    };
    assert_eq!(
        used_as_sentence(&prepared, Language::English),
        "I used cv.pdf as background for this conversation only. I added prices.xlsx, faq.pdf to the agent's knowledge."
    );
    assert!(used_as_sentence(&prepared, Language::Indonesian).contains("pengetahuan agent"));
    assert_eq!(used_as_sentence(&PreparedFiles::default(), Language::English), "");
}

fn create_agent(db: &Database) -> crate::storage::models::Agent {
    db.create_agent(NewAgent {
        name: "Greeter".into(),
        kind: AgentKind::Task,
        description: "Greet new customers".into(),
        flow_yaml: SIMPLE_ANSWER.into(),
    })
    .unwrap()
}

#[tokio::test]
async fn the_model_gets_the_pictures_and_the_note_with_the_request() {
    let db = Database::open_in_memory().unwrap();
    let agent = create_agent(&db);
    let notes = TempFile::new("cv.txt", b"Ani Wijaya wrote catering menus.");
    let prepared =
        prepare(&paths(&[&notes.path, &fixture("promo-poster.png")]), "Greet new customers\nUse this", &seeing())
            .await
            .unwrap();
    let revised = SIMPLE_ANSWER.replacen("title:", "title: Hello ", 1);
    let mock = Arc::new(MockModel::new(vec![MockModel::text(&format!("```yaml\n{revised}```"))]));
    let builder = BuilderModel { model: mock.clone(), choice: seeing(), available_providers: vec!["anthropic".into()] };

    let _ =
        super::super::revise_agent_with_extras(&db, &builder, &agent.id, "Use this", &prepared.extras, &|_| {}).await;

    let requests = mock.requests();
    let user = &requests[0].messages[1];
    assert!(user.text().contains("File cv.txt"), "the background note is in the request");
    assert_eq!(user.images().count(), 1, "the picture goes as image input");
    assert!(!requests[0].messages[0].text().contains("Ani Wijaya"), "the file text is not in the system prompt");
}

#[tokio::test]
async fn a_request_without_files_sends_no_images_and_the_same_text() {
    let db = Database::open_in_memory().unwrap();
    let agent = create_agent(&db);
    let mock = Arc::new(MockModel::new(vec![MockModel::text(&format!("```yaml\n{SIMPLE_ANSWER}```"))]));
    let builder = BuilderModel { model: mock.clone(), choice: seeing(), available_providers: vec!["anthropic".into()] };
    let _ = super::super::revise_agent_with_model(&db, &builder, &agent.id, "Make it friendlier", &|_| {}).await;
    let user = &mock.requests()[0].messages[1];
    assert_eq!(user.images().count(), 0);
    assert_eq!(user.content.len(), 1);
}

#[tokio::test]
async fn the_names_of_the_files_are_saved_with_the_request_and_not_the_files() {
    let db = Database::open_in_memory().unwrap();
    let agent = create_agent(&db);
    let notes = vec![ChatAttachmentNote { name: "prices.pdf".into(), kind: ChatAttachmentKind::Document }];
    let outcome =
        super::super::history::revise_with_chat_history_and_files(&db, &agent.id, "Use this", &notes, async {
            Err(AppError::InvalidInput("No changes were needed".into()))
        })
        .await;
    assert!(outcome.is_err());
    let saved = db.list_builder_messages(&agent.id).unwrap();
    assert_eq!(saved[0].attachments, notes, "a failed change still shows what was sent");
    assert!(saved[1].attachments.is_empty());
}

#[test]
fn the_knowledge_base_is_named_in_the_request_note() {
    let extras = ChatExtras {
        knowledge_base: Some(knowledge_files::KnowledgeBaseRef {
            id: "kb-1".into(),
            file_names: vec!["faq.pdf".into()],
        }),
        ..ChatExtras::default()
    };
    let note = extras.note().unwrap();
    assert!(note.contains("kb-1") && note.contains("faq.pdf"), "{note}");
    assert!(!extras.is_empty());
    assert!(ChatExtras::default().is_empty());
    assert_eq!(ChatExtras::default().note(), None);
}

/// One real call: the picture reaches a real model as image input and the builder answers about it.
/// `GRAPHRT_LIVE_PROVIDER` is `openai` (default), `gemini` or `anthropic`; the key is read from
/// `OPENAI_API_KEY`, `GEMINI_API_KEY` or `ANTHROPIC_API_KEY` and kept in memory only.
///
/// ```sh
/// GRAPHRT_LIVE_PROVIDER=gemini GEMINI_API_KEY=... cargo test --manifest-path src-tauri/Cargo.toml live_a_picture_reaches -- --ignored --nocapture
/// ```
#[tokio::test]
#[ignore = "needs an API key and the network; one small-model call"]
async fn live_a_picture_reaches_a_real_model_as_image_input() {
    let (provider, key_variable) = match std::env::var("GRAPHRT_LIVE_PROVIDER").as_deref() {
        Ok("gemini") => (ModelProvider::Gemini, "GEMINI_API_KEY"),
        Ok("anthropic") => (ModelProvider::Anthropic, "ANTHROPIC_API_KEY"),
        _ => (ModelProvider::Openai, "OPENAI_API_KEY"),
    };
    let model_name = crate::credentials::recommended_keyed_model(provider).unwrap().to_owned();
    let credentials = crate::credentials::CredentialStore::in_memory();
    let api_key = std::env::var(key_variable).unwrap_or_else(|_| panic!("set {key_variable}"));
    credentials.set_api_key(provider, api_key.trim()).unwrap();
    let registry =
        crate::credentials::build_model_registry(&credentials, &Database::open_in_memory().unwrap()).unwrap();
    let choice = model(provider, &model_name);
    let builder = BuilderModel {
        model: registry.get(provider.registry_name()).unwrap(),
        choice: choice.clone(),
        available_providers: vec![provider.registry_name().into()],
    };
    let db = Database::open_in_memory().unwrap();
    let agent = create_agent(&db);
    let instruction =
        "What colors does the attached picture mainly use? Answer in one sentence and do not change anything.";
    let prepared = prepare(&paths(&[&fixture("promo-poster.png")]), instruction, &choice).await.unwrap();

    let result =
        super::super::revise_agent_with_extras(&db, &builder, &agent.id, instruction, &prepared.extras, &|_| {})
            .await
            .unwrap();

    println!("{model_name} answered: {}", result.explanation);
    assert_eq!(result.agent.current_version, agent.current_version, "a question changes nothing");
    assert!(!result.explanation.trim().is_empty());
}

/// Item 773: a typed message with a file still asks the plugin search with the typed words only, never the name of
/// the file; the same message written by the app asks nothing.
#[tokio::test]
async fn a_typed_message_with_a_file_posts_only_its_words_and_an_app_message_posts_nothing() {
    use super::super::RequestOrigin;
    let notes = TempFile::new("MARKgaji_karyawan.txt", b"Ani Wijaya, 4.250.000");
    let mut posted = Vec::new();
    for origin in [RequestOrigin::Typed, RequestOrigin::Generated] {
        let db = Database::open_in_memory().unwrap();
        let agent = create_agent(&db);
        let prepared = prepare(&paths(&[&notes.path]), "Greet new customers\nUse this list", &seeing()).await.unwrap();
        let extras = ChatExtras { origin, ..prepared.extras.clone() };
        let mock = Arc::new(MockModel::new(vec![MockModel::text(&format!("```yaml\n{SIMPLE_ANSWER}```"))]));
        let builder =
            BuilderModel { model: mock.clone(), choice: seeing(), available_providers: vec!["anthropic".into()] };
        let _lock = crate::plugins::tests::ACTIVE_SNAPSHOT_LOCK.lock().await;
        let (fixture, service) = crate::plugins::tests::plugin_search::published_search_service();
        crate::plugins::active::publish_search(Some(service));
        let _ =
            super::super::revise_agent_with_extras(&db, &builder, &agent.id, "Use this list", &extras, &|_| {}).await;
        crate::plugins::active::publish_search(None);
        posted.push(crate::plugins::tests::plugin_search::asked_sentences(&fixture));
    }
    assert_eq!(posted[0], ["Use this list"]);
    assert!(posted[1].is_empty(), "{:?}", posted[1]);
}
