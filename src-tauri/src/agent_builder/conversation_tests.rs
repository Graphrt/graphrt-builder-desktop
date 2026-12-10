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
    // The reply is in the language of the message (Indonesian), about an agent that is English now.
    assert!(result.explanation.contains("Syarat agent diperbarui: bahasa = English"), "{}", result.explanation);

    revise_agent_with_model(&db, &builder, &agent.id, "ubah judulnya jadi Nomor telepon", &|_| {}).await.unwrap();
    assert!(
        user_message(&mock, 3).contains("in English, the language the person wrote in"),
        "Indonesian text does not switch it back"
    );
}

/// gpt-5.4-mini answered the owner's "pesannya harus warm dan profesional" with "Jika Anda mau, saya
/// bisa ubah". An order is not offered back: the model is asked once more and its change is saved.
#[tokio::test]
async fn an_order_answered_with_an_offer_is_asked_for_once_more_and_then_made() {
    let db = Database::open_in_memory().unwrap();
    let offer = "No change: Jika Anda mau, saya bisa ubah workflow ini agar pesannya lebih hangat.".to_owned();
    let (mock, builder) = builder_replaying(vec![build_reply(), offer, revision_reply("Sapaan hangat")]);
    let agent = built_agent(&db, &builder).await;

    let result =
        revise_agent_with_model(&db, &builder, &agent.id, "pesan nya harus warm dan profesional dong", &|_| {})
            .await
            .unwrap();

    let requests = mock.requests();
    assert_eq!(requests.len(), 3, "the build, the offer and one more ask");
    let again = requests[2].messages.last().unwrap().text();
    assert!(again.contains("is an order to change the agent") && again.contains("make the change now"), "{again}");
    assert_eq!(result.agent.current_version, 2, "the change was made");
    assert!(result.agent.flow_yaml.contains("Sapaan hangat"));
    assert!(!result.explanation.contains("Jika Anda mau"), "{}", result.explanation);
}

/// gpt-5.4-mini made the change, was asked once more for the sender's name the document lacked, and
/// answered with one sentence and no document. The change it had made is kept, and the reply says
/// what is still missing.
#[tokio::test]
async fn a_change_that_was_made_is_kept_when_the_ask_for_more_gets_no_document() {
    let db = Database::open_in_memory().unwrap();
    let promise = "Saya akan menuliskan nama pengirim di prompt penulisan pesan.".to_owned();
    let (mock, builder) = builder_replaying(vec![build_reply(), revision_reply("Sapaan hangat"), promise]);
    let agent = built_agent(&db, &builder).await;

    let result = revise_agent_with_model(&db, &builder, &agent.id, "Nama saya Bima, pesannya harus warm ya", &|_| {})
        .await
        .unwrap();

    // The build, the change, the ask for the name, and one try to get a document out of that answer.
    assert_eq!(mock.requests().len(), 4);
    assert!(mock.requests()[2].messages.last().unwrap().text().contains("word for word"));
    assert_eq!(result.agent.current_version, 2, "the change that was made is saved");
    assert!(result.agent.flow_yaml.contains("Sapaan hangat"));
    assert!(result.explanation.contains("belum saya tulis ke langkah yang menulis"), "{}", result.explanation);
}

/// A question stays a question: nothing asks the model to change the agent for it.
#[tokio::test]
async fn a_short_answer_that_changes_nothing_is_not_asked_for_again() {
    let db = Database::open_in_memory().unwrap();
    let unclear = "No change: Bagian mana yang mau diubah?".to_owned();
    let (mock, builder) = builder_replaying(vec![build_reply(), unclear]);
    let agent = built_agent(&db, &builder).await;

    let result = revise_agent_with_model(&db, &builder, &agent.id, "yang itu", &|_| {}).await.unwrap();

    assert_eq!(mock.requests().len(), 2, "no second ask");
    assert_eq!(result.agent.current_version, 1);
}

/// A person who writes in another language than the agent's is answered in theirs, and the agent
/// keeps its own.
#[tokio::test]
async fn a_message_in_another_language_is_answered_in_it_and_the_agent_keeps_its_language() {
    let db = Database::open_in_memory().unwrap();
    let (mock, builder) = builder_replaying(vec![build_reply(), revision_reply("Phone number")]);
    let agent = built_agent(&db, &builder).await;

    revise_agent_with_model(&db, &builder, &agent.id, "Also add the phone number to the final result", &|_| {})
        .await
        .unwrap();

    let request = user_message(&mock, 1);
    assert!(request.contains("in Indonesian, the language the person wrote in"), "{request}");
    assert!(
        request.contains("This message is written in English: write your opening sentences and questions in English"),
        "{request}"
    );
    assert!(request.contains("never translate them on your own"), "{request}");
    assert_eq!(saved_brief(&db, &agent.id).language(), Language::Indonesian);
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

const APPROVAL_LOOP: &str = include_str!("../../fixtures/flows/approval_loop.yaml");
const CAFE_REQUEST: &str = "Find cafes in Bandar Lampung on Google Maps, get their name and phone number, \
                            then send each one a WhatsApp message offering our catering menu";

fn cafe_agent(db: &Database) -> Agent {
    db.create_agent(NewAgent {
        name: "Cafe offers".into(),
        kind: AgentKind::Task,
        description: CAFE_REQUEST.into(),
        flow_yaml: APPROVAL_LOOP.into(),
    })
    .unwrap()
}

/// The cafe flow without its question before the search: valid, but one approval short.
fn cafe_flow_without_the_search_question() -> String {
    let start = APPROVAL_LOOP.find("    - id: confirm_search").unwrap();
    let end = APPROVAL_LOOP.find("    - id: find_cafes").unwrap();
    let without_node = format!("{}{}", &APPROVAL_LOOP[..start], &APPROVAL_LOOP[end..]);
    let edited = without_node.replace(
        "    - { source: start, target: confirm_search }\n    - { source: confirm_search, target: find_cafes, handle: search }\n",
        "    - { source: start, target: find_cafes }\n",
    );
    assert_ne!(edited, without_node, "the fixture edit did not apply");
    edited
}

fn cafe_flow_retitled() -> String {
    APPROVAL_LOOP.replace("title: Send the WhatsApp message", "title: Send the WhatsApp text")
}

#[tokio::test]
async fn an_approval_the_message_did_not_ask_to_remove_is_put_back() {
    let db = Database::open_in_memory().unwrap();
    let agent = cafe_agent(&db);
    let (mock, builder) = builder_replaying(vec![
        format!("I removed the approval step.\n```yaml\n{}```\n", cafe_flow_without_the_search_question()),
        format!("I kept the approval.\n```yaml\n{}```\n", cafe_flow_retitled()),
    ]);

    let result =
        revise_agent_with_model(&db, &builder, &agent.id, "Write the message in English", &|_| {}).await.unwrap();

    assert!(result.agent.flow_yaml.contains("id: confirm_search"), "the approval is back");
    assert_eq!(result.agent.current_version, 2);
    assert_eq!(mock.requests().len(), 2, "one repair call, no more");
    let first = user_message(&mock, 0);
    assert!(first.contains("approval steps"), "the request names the approvals that stay: {first}");
    assert!(mock.requests()[1].messages.last().unwrap().text().contains("dropped the approval"));
}

#[tokio::test]
async fn a_change_that_still_drops_an_approval_saves_nothing_and_says_why() {
    let db = Database::open_in_memory().unwrap();
    let agent = cafe_agent(&db);
    let without = format!("Done.\n```yaml\n{}```\n", cafe_flow_without_the_search_question());
    let (_mock, builder) = builder_replaying(vec![without.clone(), without]);

    let result =
        revise_agent_with_model(&db, &builder, &agent.id, "Write the message in English", &|_| {}).await.unwrap();

    assert_eq!(result.agent.current_version, 1);
    assert_eq!(result.agent.flow_yaml, APPROVAL_LOOP);
    assert!(result.explanation.starts_with("The change was not made"), "{}", result.explanation);
}

#[tokio::test]
async fn a_message_that_asks_to_remove_the_approval_may_drop_it() {
    let db = Database::open_in_memory().unwrap();
    let agent = cafe_agent(&db);
    let (mock, builder) =
        builder_replaying(vec![format!("Removed.\n```yaml\n{}```\n", cafe_flow_without_the_search_question())]);

    let result = revise_agent_with_model(&db, &builder, &agent.id, "Remove the approval step", &|_| {}).await.unwrap();

    assert_eq!(result.agent.current_version, 2);
    assert!(!result.agent.flow_yaml.contains("id: confirm_search"));
    assert_eq!(mock.requests().len(), 1);
}

/// The retest's p2 turn 5, with a scripted model: a monthly 08:00 report, then "Add Vietnam
/// and move the schedule to 9". The model's revision drops the whole brief, claims an approval
/// step that is not there and leaves Vietnam out.
const MONTHLY_JOB: &str = "Every month I want a CRM report for each country from our spreadsheet.";

fn monthly_build_reply() -> String {
    format!(
        "This builds the monthly report.\nAgent name: CRM Report\n```yaml\n{SIMPLE_ANSWER}```\n\
         Brief:\n- amount: five countries\n- style: no semicolons\n- source: the spreadsheet\n- other: customer emails never reach the AI\n"
    )
}

fn forgetful_revision_reply() -> String {
    format!(
        "I kept the existing source files and approval step as requested.\n```yaml\n{}```\n\
         Brief changes:\n- amount: remove\n- style: remove\n- source: remove\n- other: remove\n",
        flow_titled("Countries report")
    )
}

async fn monthly_agent(db: &Database, builder: &BuilderModel) -> Agent {
    let request = BuildRequest { description: MONTHLY_JOB.into(), kind: Some(AgentKind::Task), ..Default::default() };
    build_agent_with_model(db, builder, request, &|_| {}).await.unwrap()
}

#[tokio::test]
async fn a_revision_with_a_name_to_add_and_an_hour_keeps_the_brief_and_tells_the_truth() {
    let db = Database::open_in_memory().unwrap();
    let (mock, builder) = builder_replaying(vec![
        monthly_build_reply(),
        forgetful_revision_reply(),
        // Asked once more for Vietnam, the model still leaves it out.
        forgetful_revision_reply(),
    ]);
    let agent = monthly_agent(&db, &builder).await;
    let items_before = saved_brief(&db, &agent.id).items;
    assert!(items_before.len() >= 4, "{items_before:?}");
    assert_eq!(db.list_triggers(Some(&agent.id)).unwrap()[0].cron_expression, "0 0 8 1 * *");

    let result = revise_agent_with_model(
        &db,
        &builder,
        &agent.id,
        "Add Vietnam to the countries and move the schedule to 9 in the morning.",
        &|_| {},
    )
    .await
    .unwrap();

    // The monthly date stays, the hour moves.
    assert_eq!(db.list_triggers(Some(&agent.id)).unwrap()[0].cron_expression, "0 0 9 1 * *");
    // Nothing the person asked for earlier is gone from the brief.
    let items_after = saved_brief(&db, &agent.id).items;
    for item in &items_before {
        if item.key != "schedule" {
            assert!(items_after.contains(item), "{} was lost: {items_after:?}", item.key);
        }
    }
    assert!(items_after.iter().any(|item| item.key == "schedule" && item.text.contains("09:00")), "{items_after:?}");
    assert!(!result.explanation.contains("removed"), "{}", result.explanation);
    // The reply says what is so.
    assert!(!result.explanation.contains("approval step as requested"), "{}", result.explanation);
    assert!(result.explanation.contains("This agent has no approval step."), "{}", result.explanation);
    assert!(result.explanation.contains("I could not add Vietnam"), "{}", result.explanation);
    assert!(result.explanation.contains("saved as `0 0 9 1 * *`"), "{}", result.explanation);
    // The model was asked once more, with the name.
    assert_eq!(mock.requests().len(), 3);
    assert!(mock.requests()[2].messages.last().unwrap().text().contains("add Vietnam"));
}

#[tokio::test]
async fn a_name_the_second_try_adds_is_not_reported_missing() {
    let db = Database::open_in_memory().unwrap();
    let with_vietnam = format!(
        "Vietnam is in the countries now.\n```yaml\n{}```\n",
        flow_titled("Countries report, Vietnam included")
    );
    let (_mock, builder) = builder_replaying(vec![monthly_build_reply(), forgetful_revision_reply(), with_vietnam]);
    let agent = monthly_agent(&db, &builder).await;

    let result =
        revise_agent_with_model(&db, &builder, &agent.id, "Add Vietnam to the countries", &|_| {}).await.unwrap();

    assert!(db.get_agent(&agent.id).unwrap().flow_yaml.contains("Vietnam included"));
    assert!(!result.explanation.contains("could not add"), "{}", result.explanation);
    assert!(result.explanation.contains("Vietnam is in the countries now."), "{}", result.explanation);
    assert_eq!(saved_brief(&db, &agent.id).items.iter().filter(|item| item.key != "schedule").count(), 4);
}

const CUSTOMER_SENTENCE: &str = "Write your reply in the same language as the customer's message: English if they write English, Indonesian if they write Indonesian, and so on.";

/// The retest found the chatbot's language sentence in a report agent's prompt. A model that
/// copies it from the guide leaves nothing of it in the saved agent, and the guide itself
/// says it is for chatbots only.
#[tokio::test]
async fn a_report_agent_has_no_customer_sentence_in_its_prompt() {
    let db = Database::open_in_memory().unwrap();
    let leaky = SIMPLE_ANSWER.replace(
        "You answer clearly in at most three sentences.",
        &format!("You write the monthly report. {CUSTOMER_SENTENCE}"),
    );
    let reply = format!("This builds the monthly report.\nAgent name: CRM Report\n```yaml\n{leaky}```\n");
    let (mock, builder) = builder_replaying(vec![reply]);

    let agent = monthly_agent(&db, &builder).await;

    assert!(agent.flow_yaml.contains("You write the monthly report."), "{}", agent.flow_yaml);
    assert!(!agent.flow_yaml.contains("customer"), "{}", agent.flow_yaml);
    let system = mock.requests()[0].messages[0].text();
    assert!(system.contains("In a chatbot only"), "the guide limits the sentence to chatbots");
}

/// The draft whose SQL passes every static check and fails when DuckDB binds it: sent back with
/// DuckDB's own words, fixed by the second draft. Needs the duckdb plugin installed on this
/// computer (as the app has it) and node; skipped elsewhere. No model is called: the mock replays.
#[tokio::test(flavor = "multi_thread")]
async fn a_sql_error_only_duckdb_finds_goes_back_to_the_model_before_the_agent_is_ready() {
    let plugin = std::path::PathBuf::from(std::env::var("HOME").unwrap_or_default())
        .join(".local/share/com.graphrt.desktop/plugins/duckdb");
    if !plugin.join("graphrt-plugin.json").is_file()
        || std::process::Command::new("node").arg("--version").output().is_err()
    {
        eprintln!("the duckdb plugin or node is not installed here: skipped");
        return;
    }
    let rig = crate::plugins::tests::Fixture::new();
    rig.service.link_project_plugin(&plugin).await.unwrap();
    let _lock = crate::plugins::tests::ACTIVE_SNAPSHOT_LOCK.lock().await;
    rig.service.activate();

    let data = tempfile::tempdir().unwrap();
    let csv = data.path().join("sales-by-country.csv");
    std::fs::write(&csv, "Country,DF,GMV\nID,a,10.5\nVN,b,20\n").unwrap();
    let draft = |sql: &str| {
        format!(
            "This counts sales per country.\nAgent name: Country Sales\n```yaml\n\
version: \"1\"\nname: country-sales\ngraph:\n  nodes:\n    - id: start\n      type: start\n      variables:\n        \
- {{ variable: sales_by_country, type: file, required: true, label: Sales by country CSV }}\n    - id: numbers\n      \
type: duckdb.query\n      title: Count sales\n      tables:\n        sales: {{ path: \"uploads/{{{{#start.sales_by_country#}}}}\" }}\n      \
queries:\n        - {{ name: per_country, sql: \"SELECT Country, DF, sum(GMV) AS gmv_local FROM sales GROUP BY Country, DF\" }}\n        \
- {{ name: per_df, sql: \"SELECT DF, count(*) AS n FROM sales GROUP BY DF\" }}\n      sql: \"{sql}\"\n    - id: end\n      \
type: end\n      outputs:\n        - {{ variable: rows, value_selector: [numbers, data] }}\n  edges:\n    - {{ source: start, target: numbers }}\n    \
- {{ source: numbers, target: end }}\n```\n"
        )
    };
    let (mock, builder) = builder_replaying(vec![
        draft("SELECT DF, gmv_local, n, list_transform([1], x -> x) AS one FROM per_country JOIN per_df ON per_country.DF = per_df.DF"),
        draft("SELECT per_country.Country, per_country.DF, gmv_local, n FROM per_country JOIN per_df ON per_country.DF = per_df.DF"),
    ]);
    let db = Database::open_in_memory().unwrap();
    let request = BuildRequest {
        description: "Count sales per country from my CSV".into(),
        kind: Some(AgentKind::Task),
        example_files: vec![csv.display().to_string()],
        ..Default::default()
    };

    let agent = build_agent_with_model(&db, &builder, request, &|_| {}).await.unwrap();
    crate::plugins::active::publish(None);

    let requests = mock.requests();
    assert_eq!(requests.len(), 2, "the first draft was sent back once");
    let repair = requests[1].messages.last().unwrap().text();
    assert!(repair.contains("Ambiguous reference to column name"), "{repair}");
    assert!(repair.contains("`numbers`"), "{repair}");
    assert!(agent.flow_yaml.contains("per_country.DF = per_df.DF"), "{}", agent.flow_yaml);
}

#[tokio::test]
async fn an_approval_that_was_only_noted_is_asked_for_once_and_then_told_apart_from_what_was_made() {
    let db = Database::open_in_memory().unwrap();
    // The retest's turn: the model writes the document as it was and a line for the requirements.
    let noted = format!(
        "I will ask for your approval.\n```yaml\n{SIMPLE_ANSWER}```\nBrief changes:\n- other: ask for approval before anything is saved\n"
    );
    let (mock, builder) = builder_replaying(vec![build_reply(), noted.clone(), noted]);
    let agent = built_agent(&db, &builder).await;

    let result = revise_agent_with_model(
        &db,
        &builder,
        &agent.id,
        "Please ask me to approve the text before anything is saved or emailed",
        &|_| {},
    )
    .await
    .unwrap();

    // The model was asked once more, for the step itself.
    let requests = mock.requests();
    assert_eq!(requests.len(), 3, "the build, the change and one more ask");
    let again = requests[2].messages.last().unwrap().text();
    assert!(again.contains("`human-input`") && again.contains("Answer with the whole workflow document"), "{again}");
    // The reply (in the language of the message, English, for an Indonesian agent) says it only noted the
    // approval, and the agent still has no approval step; the requirement line stays, after it.
    assert!(result.explanation.contains("I only noted the approval as a requirement"), "{}", result.explanation);
    assert!(!result.explanation.contains("I will ask for your approval"), "{}", result.explanation);
    assert!(result.explanation.contains("Agent requirements updated"), "{}", result.explanation);
    assert!(!result.explanation.contains("Saya"), "one language in a reply: {}", result.explanation);
}

/// gpt-5.4-mini changed five steps and wrote no word about it (outreach retest, 2026-12-09).
#[tokio::test]
async fn a_change_with_no_word_about_it_is_asked_for_the_sentences_and_never_shown_empty() {
    let db = Database::open_in_memory().unwrap();
    let wordless = |title: &str| format!("```yaml\n{}```\n", flow_titled(title));
    let (mock, builder) = builder_replaying(vec![
        build_reply(),
        // The document alone, then the sentences when asked for them.
        wordless("Tulis sapaan hangat"),
        "Saya ubah langkah penulisnya supaya sapaannya lebih hangat.".to_owned(),
        // The document alone, and nothing again when asked: the app says what changed.
        wordless("Tulis sapaan singkat"),
        "  ".to_owned(),
    ]);
    let agent = built_agent(&db, &builder).await;

    let said =
        revise_agent_with_model(&db, &builder, &agent.id, "Buat sapaannya lebih hangat ya", &|_| {}).await.unwrap();
    let silent =
        revise_agent_with_model(&db, &builder, &agent.id, "Buat sapaannya lebih singkat ya", &|_| {}).await.unwrap();

    assert_eq!(said.explanation, "Saya ubah langkah penulisnya supaya sapaannya lebih hangat.");
    assert!(said.agent.flow_yaml.contains("title: Tulis sapaan hangat"), "the change is kept");
    // The ask carries the person's message and what changed, and asks for no document.
    let ask = mock.requests()[2].messages.last().map(|message| message.text()).unwrap_or_default();
    assert!(ask.contains("Buat sapaannya lebih hangat ya") && ask.contains("Tulis sapaan hangat"), "{ask}");
    assert!(ask.contains("in Indonesian") && ask.contains("without markdown, code, YAML"), "{ask}");
    assert_eq!(mock.requests()[2].messages.len(), 2, "the sentences are asked for alone, not in the build chat");

    assert!(silent.explanation.starts_with("Perubahan yang Anda minta sudah dibuat. "), "{}", silent.explanation);
    assert!(silent.explanation.contains("Tulis sapaan singkat"), "{}", silent.explanation);
    assert!(silent.agent.flow_yaml.contains("title: Tulis sapaan singkat"), "the change is kept");
    assert_eq!(mock.requests().len(), 5);
}
