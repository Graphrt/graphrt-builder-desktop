//! Whole chats with a scripted model: what the builder keeps and what it leaves alone from
//! one message to the next. No real model is called.

use std::sync::Arc;

use graphrt_llm::mock::MockModel;

use super::language::Language;
use super::*;
use crate::storage::models::NewAgent;

const SIMPLE_ANSWER: &str = include_str!("../../fixtures/flows/simple_answer.yaml");

/// The owner's job, as an Indonesian chat message.
const JOB: &str = "Setiap jam 10 pagi tolong cari 10 bisnis di Bandar Lampung lalu tulis sapaan yang soft dan warm, \
                   beda tiap hari";

fn builder_replaying(replies: Vec<String>) -> (Arc<MockModel>, BuilderModel) {
    let mock = Arc::new(MockModel::new(replies.iter().map(|reply| MockModel::text(reply)).collect()));
    let builder = BuilderModel {
        model: mock.clone(),
        choice: ModelChoice { provider: ModelProvider::Anthropic, name: "claude-haiku-4-5".into() },
        available_providers: vec!["openai".into(), "anthropic".into()],
    };
    (mock, builder)
}

/// The simple answer flow with its step titled `title`: a change the revision can save.
fn flow_titled(title: &str) -> String {
    SIMPLE_ANSWER.replace("title: Answer the question", &format!("title: {title}"))
}

fn build_reply() -> String {
    format!(
        "Agen ini mencari bisnis dan menulis sapaan.\nAgent name: Sapaan Bisnis\n```yaml\n{SIMPLE_ANSWER}```\n\
         Brief:\n- amount: 10 bisnis di Bandar Lampung\n- style: soft dan warm, beda tiap hari\n"
    )
}

fn revision_reply(title: &str) -> String {
    format!("Saya ubah judulnya.\n```yaml\n{}```\n", flow_titled(title))
}

async fn built_agent(db: &Database, builder: &BuilderModel) -> Agent {
    let request = BuildRequest { description: JOB.into(), kind: Some(AgentKind::Task), ..Default::default() };
    build_agent_with_model(db, builder, request, &|_| {}).await.unwrap()
}

fn saved_brief(db: &Database, agent_id: &str) -> brief::Brief {
    let value = db.get_agent_setting(agent_id, brief::SETTING_KEY).unwrap().expect("a saved brief");
    serde_json::from_value(value).unwrap()
}

fn user_message(mock: &MockModel, call: usize) -> String {
    mock.requests()[call].messages[1].text()
}

#[tokio::test]
async fn the_schedule_amount_and_style_reach_every_one_of_five_revisions() {
    let db = Database::open_in_memory().unwrap();
    let mut replies = vec![build_reply()];
    replies.extend((1..=5).map(|number| revision_reply(&format!("Step {number}"))));
    let (mock, builder) = builder_replaying(replies);
    let agent = built_agent(&db, &builder).await;

    let brief = saved_brief(&db, &agent.id);
    assert_eq!(brief.language(), Language::Indonesian);
    let before = brief.clone();

    for number in 1..=5 {
        let instruction = format!("Judul langkahnya jadi Step {number}");
        revise_agent_with_model(&db, &builder, &agent.id, &instruction, &|_| {}).await.unwrap();
        let request = user_message(&mock, number);
        assert!(request.contains("setiap hari pukul 10:00"), "revision {number}: {request}");
        assert!(request.contains("10 bisnis di Bandar Lampung"), "revision {number}: {request}");
        assert!(request.contains("beda tiap hari"), "revision {number}: {request}");
        assert!(request.contains(JOB), "the original request is sent too: {request}");
    }

    assert_eq!(saved_brief(&db, &agent.id), before, "revisions that did not touch the brief leave it as it was");
    assert_eq!(db.get_agent(&agent.id).unwrap().current_version, 6);
    assert_eq!(before.items.len(), 3, "schedule from the words, amount and style from the model: {before:?}");
}

#[tokio::test]
async fn a_deliberate_change_updates_the_brief_and_the_reply_says_so() {
    let db = Database::open_in_memory().unwrap();
    let changed = format!(
        "Jumlahnya jadi 20.\n```yaml\n{}```\nBrief changes:\n- amount: 20 bisnis di Bandar Lampung\n",
        flow_titled("Cari 20")
    );
    let (_mock, builder) = builder_replaying(vec![build_reply(), changed]);
    let agent = built_agent(&db, &builder).await;

    let result =
        revise_agent_with_model(&db, &builder, &agent.id, "Cari 20 bisnis saja, bukan 10", &|_| {}).await.unwrap();

    let brief = saved_brief(&db, &agent.id);
    assert!(brief.items.iter().any(|item| item.key == "amount" && item.text.starts_with("20 bisnis")), "{brief:?}");
    assert!(brief.items.iter().any(|item| item.key == "schedule"), "the schedule is still there");
    assert!(
        result.explanation.contains("Syarat agent diperbarui: jumlah = 20 bisnis di Bandar Lampung"),
        "{}",
        result.explanation
    );
}

#[tokio::test]
async fn a_complaint_and_a_question_change_nothing_and_are_answered() {
    let db = Database::open_in_memory().unwrap();
    let (mock, builder) = builder_replaying(vec![
        build_reply(),
        "No change: Sapaan memakai teks template yang bocor. Mau saya perbaiki supaya sapaannya ditulis ulang tiap hari?"
            .into(),
        "No change: File itu daftar lokasi yang dicari agent.".into(),
    ]);
    let agent = built_agent(&db, &builder).await;
    let flow_before = db.get_agent(&agent.id).unwrap().flow_yaml;

    let complaint = revise_agent_with_model(&db, &builder, &agent.id, "kok sapaannya gini", &|_| {}).await.unwrap();
    let question =
        revise_agent_with_model(&db, &builder, &agent.id, "File sumber lokasi ini buat apa?", &|_| {}).await.unwrap();

    for result in [&complaint, &question] {
        assert_eq!(result.agent.current_version, 1);
        assert_eq!(result.agent.flow_yaml, flow_before);
        assert!(result.changed_step_ids.is_empty());
        assert_eq!(result.summary, "Belum ada perubahan: hanya menjawab pesanmu");
    }
    assert!(complaint.explanation.starts_with("Sapaan memakai teks template yang bocor"), "{}", complaint.explanation);
    assert_eq!(question.explanation, "File itu daftar lokasi yang dicari agent.");
    // The model was asked to answer, not to write a document, and nothing else was called.
    let requests = mock.requests();
    assert_eq!(requests.len(), 3);
    assert_eq!(requests[1].messages[0].text(), intent::ANSWER_ROLE);
    assert!(!requests[1].messages[1].text().contains("```yaml"), "no document in an answer request");
    assert!(requests[1].messages[1].text().contains("Change nothing yet"));
    assert!(requests[2].messages[1].text().contains("File sumber lokasi ini buat apa?"));
    assert_eq!(db.list_agent_versions(&agent.id).unwrap().len(), 1);
}

#[tokio::test]
async fn an_unclear_message_the_model_declines_changes_nothing() {
    let db = Database::open_in_memory().unwrap();
    let (mock, builder) =
        builder_replaying(vec![build_reply(), "No change: Bagian mana yang mau diubah, judul atau isi sapaan?".into()]);
    let agent = built_agent(&db, &builder).await;

    let result = revise_agent_with_model(&db, &builder, &agent.id, "sapaannya", &|_| {}).await.unwrap();

    assert_eq!(result.agent.current_version, 1);
    assert_eq!(result.explanation, "Bagian mana yang mau diubah, judul atau isi sapaan?");
    let revision_request = user_message(&mock, 1);
    assert!(revision_request.contains("```yaml"), "an unclear message still goes through the revision prompt");
    assert_eq!(mock.requests().len(), 2, "the decline took no second call");
}

#[tokio::test]
async fn the_language_stays_through_short_english_messages_and_changes_only_when_named() {
    let db = Database::open_in_memory().unwrap();
    let (mock, builder) = builder_replaying(vec![
        build_reply(),
        revision_reply("Add the phone number"),
        revision_reply("Phone number"),
        revision_reply("Nomor telepon"),
    ]);
    let agent = built_agent(&db, &builder).await;
    let indonesian = "in Indonesian, the language the person wrote in";

    revise_agent_with_model(&db, &builder, &agent.id, "Also add the phone number to the final result", &|_| {})
        .await
        .unwrap();
    assert!(user_message(&mock, 1).contains(indonesian), "an English message does not switch the agent");
    assert_eq!(saved_brief(&db, &agent.id).language(), Language::Indonesian);

    let result =
        revise_agent_with_model(&db, &builder, &agent.id, "tolong terjemahkan semuanya ke bahasa inggris", &|_| {})
            .await
            .unwrap();
    assert!(
        user_message(&mock, 2).contains("in English, the language the person wrote in"),
        "{}",
        user_message(&mock, 2)
    );
    assert_eq!(saved_brief(&db, &agent.id).language(), Language::English);
    assert!(result.explanation.contains("Agent requirements updated: language = English"), "{}", result.explanation);

    revise_agent_with_model(&db, &builder, &agent.id, "ubah judulnya jadi Nomor telepon", &|_| {}).await.unwrap();
    assert!(
        user_message(&mock, 3).contains("in English, the language the person wrote in"),
        "Indonesian text does not switch it back"
    );
}

#[tokio::test]
async fn an_agent_built_before_briefs_gets_one_from_its_original_request() {
    let db = Database::open_in_memory().unwrap();
    let agent = db
        .create_agent(NewAgent {
            name: "Sapaan Bisnis".into(),
            kind: AgentKind::Task,
            description: JOB.into(),
            flow_yaml: SIMPLE_ANSWER.into(),
        })
        .unwrap();
    let (mock, builder) = builder_replaying(vec![revision_reply("Judul baru")]);

    revise_agent_with_model(&db, &builder, &agent.id, "ubah judulnya jadi Judul baru", &|_| {}).await.unwrap();

    let request = user_message(&mock, 0);
    assert!(request.contains("- schedule: setiap hari pukul 10:00"), "{request}");
    assert!(request.contains("- language: Indonesian"), "{request}");
    assert!(request.contains(JOB), "{request}");
}

#[tokio::test]
async fn the_latest_chat_messages_go_with_a_short_reply() {
    let db = Database::open_in_memory().unwrap();
    let (mock, builder) = builder_replaying(vec![
        build_reply(),
        "No change: Mau saya hapus teks template itu dari sapaan?".into(),
        revision_reply("Sapaan bersih"),
    ]);
    let agent = built_agent(&db, &builder).await;
    let first = revise_agent_with_model(&db, &builder, &agent.id, "kok sapaannya gini", &|_| {}).await.unwrap();
    // The chat keeps both sides, as the screen saves them.
    history::revise_with_chat_history(&db, &agent.id, "kok sapaannya gini", async { Ok(first) }).await.unwrap();

    revise_agent_with_model(&db, &builder, &agent.id, "ya", &|_| {}).await.unwrap();

    let request = user_message(&mock, 2);
    assert!(request.contains("Builder: Mau saya hapus teks template itu dari sapaan?"), "{request}");
    assert!(request.contains("Person: kok sapaannya gini"), "{request}");
}
