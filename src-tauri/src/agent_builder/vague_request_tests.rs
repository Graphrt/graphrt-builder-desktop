//! Whole chats with a scripted model about a request too thin to build from ([`vague_request`]): the questions, the
//! answer, the agent built from both and the chatbot setup it opens on (item 367). No real model is called.

use std::sync::Arc;

use graphrt_llm::mock::MockModel;

use super::*;

const CHATBOT_FLOW: &str = include_str!("../../fixtures/flows/chatbot_handoff.yaml");
const SIMPLE_ANSWER: &str = include_str!("../../fixtures/flows/simple_answer.yaml");

const JOB_LINE: &str = "Kamu menjawab pelanggan Toko Kue Bu Rina soal harga kue, jam buka dan pemesanan. Kalau \
                        jawabannya tidak ada di daftar harga, bilang tidak tahu dan serahkan ke pemilik.";

fn builder_replaying(replies: &[String]) -> (Arc<MockModel>, BuilderModel) {
    let mock = Arc::new(MockModel::new(replies.iter().map(|reply| MockModel::text(reply)).collect()));
    let builder = BuilderModel {
        model: mock.clone(),
        choice: ModelChoice { provider: ModelProvider::Anthropic, name: "claude-haiku-4-5".into() },
        available_providers: vec!["openai".into(), "anthropic".into()],
    };
    (mock, builder)
}

/// A chatbot draft as the builder writes it, with the `job` and `tone` lines of its brief.
fn chatbot_reply(name: &str, brief: &str) -> String {
    format!("Chatbot ini menjawab pelanggan.\nAgent name: {name}\n```yaml\n{CHATBOT_FLOW}```\nBrief:\n{brief}\n")
}

fn first_reply(db: &Database, agent: &Agent) -> String {
    db.list_builder_messages(&agent.id).unwrap().first().and_then(|message| message.explanation.clone()).unwrap()
}

fn step_ids(agent: &Agent) -> Vec<String> {
    flow::summarize_flow(&agent.flow_yaml).unwrap().steps.into_iter().map(|step| step.id).collect()
}

fn persona(db: &Database, agent_id: &str) -> crate::chatbot_setup::ChatbotPersona {
    crate::chatbot_setup::get_chatbot_setup(db, agent_id, &|_| false.into()).unwrap().settings.persona
}

/// Builds `description` with the kind the app infers from it (as the New agent screen does when none is picked).
async fn built(db: &Database, description: &str, replies: &[String]) -> (Agent, Arc<MockModel>, Vec<BuildProgress>) {
    let _lock = crate::plugins::tests::ACTIVE_SNAPSHOT_LOCK.lock().await;
    crate::plugins::active::publish_catalog(None);
    let (mock, builder) = builder_replaying(replies);
    let progress = std::sync::Mutex::new(Vec::new());
    let request = BuildRequest { description: description.into(), ..Default::default() };
    let agent =
        build_agent_with_model(db, &builder, request, &|update| progress.lock().unwrap().push(update)).await.unwrap();
    (agent, mock, progress.into_inner().unwrap())
}

async fn said(db: &Database, agent_id: &str, message: &str, replies: &[String]) -> (RevisionResult, Arc<MockModel>) {
    let _lock = crate::plugins::tests::ACTIVE_SNAPSHOT_LOCK.lock().await;
    crate::plugins::active::publish_catalog(None);
    let (mock, builder) = builder_replaying(replies);
    let result = revise_agent_with_model(db, &builder, agent_id, message, &|_| {}).await.unwrap();
    (result, mock)
}

#[tokio::test]
async fn buatkan_saya_chatbot_is_asked_the_business_the_topics_the_knowledge_and_the_channel_first() {
    let db = Database::open_in_memory().unwrap();
    // The owner's screenshot: the model made up "Chatbot Toko Sederhana" from these three words.
    let made_up = chatbot_reply("Chatbot Toko Sederhana", "- job: Kamu menjawab pelanggan toko sederhana.");
    let (agent, mock, progress) = built(&db, "Buatkan saya chatbot", &[made_up]).await;

    assert!(mock.requests().is_empty(), "no model is called to ask");
    assert_eq!(agent.kind, AgentKind::Chatbot);
    assert_eq!(agent.name, "Chatbot baru", "no business is made up for the name");
    assert!(step_ids(&agent).iter().all(|id| id == "start" || id == "end"), "{:?}", step_ids(&agent));
    assert!(ask_first::is_waiting(&db, &agent.id));
    let reply = first_reply(&db, &agent);
    assert!(reply.starts_with("Sebelum agen ini saya buat, saya perlu tahu lebih banyak"), "{reply}");
    for asked in [
        "- Usaha kamu apa",
        "- Chatbot-nya menjawab soal apa saja?",
        "- Jawabannya diambil dari mana? (file",
        "- Pelanggan chat lewat mana? (WhatsApp, Telegram",
    ] {
        assert!(reply.contains(asked), "{asked} in {reply}");
    }
    // The screen opens the chat, where the questions are, not the chatbot's setup.
    let last = progress.last().unwrap();
    assert_eq!(last.stage, BuildStage::Done);
    assert_eq!(last.asks_first, Some(true));
}

#[tokio::test]
async fn the_answer_builds_the_chatbot_that_waited_and_its_setup_says_what_it_does() {
    let db = Database::open_in_memory().unwrap();
    let (agent, _, _) = built(&db, "Buatkan saya chatbot", &[]).await;

    let answer = "Toko Kue Bu Rina, jual kue ulang tahun. Jawab soal harga, jam buka dan pemesanan. Dari file daftar \
                  harga PDF. Lewat WhatsApp.";
    let draft = chatbot_reply("Chatbot Toko Kue Bu Rina", &format!("- job: {JOB_LINE}\n- tone: Formal"));
    let (result, mock) = said(&db, &agent.id, answer, &[draft]).await;

    assert_eq!(result.agent.id, agent.id, "the chatbot that waited is filled, no second agent");
    assert_eq!(result.agent.kind, AgentKind::Chatbot);
    assert_eq!(result.agent.name, "Chatbot Toko Kue Bu Rina");
    assert!(!ask_first::is_waiting(&db, &agent.id));
    let request = mock.requests()[0].messages[1].text();
    assert!(request.contains("Build this agent."), "a build, not a change: {request}");
    assert!(request.contains("the request was too short to build from"), "{request}");
    assert!(request.contains(&format!("and they answered\n<<<\n{answer}\n>>>")), "{request}");
    assert!(request.contains("never make up a business name"), "{request}");
    assert!(request.contains("`- job: "), "the chatbot is asked for its job line: {request}");
    // The setup opens on the task the builder wrote, never on the raw request.
    let persona = persona(&db, &agent.id);
    assert_eq!(persona.instructions, JOB_LINE);
    assert_eq!(persona.tone, "Formal");
    assert_eq!(persona.display_name, "Chatbot Toko Kue Bu Rina");
    // The job line is the setup's, not a standing requirement of the brief.
    let brief = brief::load(&db, &agent.id, &result.agent.description, None).unwrap();
    assert!(brief.items.iter().all(|item| !item.text.contains("Bu Rina")), "{brief:?}");
}

#[tokio::test]
async fn an_answer_with_no_job_line_still_does_not_leave_the_raw_request_as_what_the_chatbot_does() {
    let db = Database::open_in_memory().unwrap();
    let (agent, _, _) = built(&db, "Buatkan saya chatbot", &[]).await;
    let answer = "Klinik gigi Senyum, jawab jadwal dokter dari website kami, lewat Telegram";
    let (_, _) = said(&db, &agent.id, answer, &[chatbot_reply("Chatbot Klinik Senyum", "- channel: Telegram")]).await;

    let persona = persona(&db, &agent.id);
    assert_ne!(persona.instructions, "Buatkan saya chatbot");
    assert!(persona.instructions.contains(answer), "{}", persona.instructions);
    assert_eq!(persona.tone, "", "a tone the model did not pick stays for the owner to choose");
}

#[tokio::test]
async fn a_chatbot_request_that_says_its_job_is_built_at_once_and_its_setup_takes_the_job_line() {
    let db = Database::open_in_memory().unwrap();
    let description = "Chatbot WhatsApp untuk Toko Kue Bu Rina, jawab harga kue dan jam buka";
    let draft = chatbot_reply("Chatbot Toko Kue", &format!("- job: {JOB_LINE}\n- tone: friendly, casual indonesian"));
    let (agent, mock, progress) = built(&db, description, &[draft]).await;

    assert_eq!(mock.requests().len(), 1, "built at once");
    assert!(!ask_first::is_waiting(&db, &agent.id));
    assert!(progress.iter().all(|update| update.asks_first.is_none()), "{progress:?}");
    let persona = persona(&db, &agent.id);
    assert_eq!(persona.instructions, JOB_LINE);
    assert_eq!(persona.tone, "Friendly, casual Indonesian", "the offered tone, as the setup spells it");
}

#[tokio::test]
async fn a_thin_request_of_any_kind_waits_with_the_questions_of_its_kind() {
    let db = Database::open_in_memory().unwrap();
    let (agent, mock, _) = built(&db, "Make me an AI agent please", &[]).await;
    assert!(mock.requests().is_empty());
    assert_eq!(agent.kind, AgentKind::Task);
    assert_eq!(agent.name, "New agent");
    let reply = first_reply(&db, &agent);
    assert!(reply.starts_with("Before I build this agent I need to know a bit more"), "{reply}");
    assert!(reply.contains("- What should the agent do, from start to finish?"), "{reply}");
    assert!(reply.contains("- Where does its data come from?"), "{reply}");

    let draft = format!("This agent answers a question.\nAgent name: Question Answerer\n```yaml\n{SIMPLE_ANSWER}```\n");
    let (result, _) = said(&db, &agent.id, "Answer one question I type, in English", &[draft]).await;
    assert_eq!(result.agent.id, agent.id);
    assert!(!step_ids(&result.agent).is_empty());
}

#[tokio::test]
async fn a_thin_request_with_an_example_file_is_not_held() {
    let db = Database::open_in_memory().unwrap();
    let dir = tempfile::tempdir().unwrap();
    let example = dir.path().join("orders.csv");
    std::fs::write(&example, "order,total\nA1,10\n").unwrap();
    let _lock = crate::plugins::tests::ACTIVE_SNAPSHOT_LOCK.lock().await;
    crate::plugins::active::publish_catalog(None);
    let (mock, builder) = builder_replaying(&[]);
    let request = BuildRequest {
        description: "Buatkan saya agen".into(),
        example_files: vec![example.to_string_lossy().into_owned()],
        ..Default::default()
    };
    // The scripted model has no reply: the build reaching the model is what this checks.
    let _ = build_agent_with_model(&db, &builder, request, &|_| {}).await;
    assert!(!mock.requests().is_empty(), "the file says what the job is: the model is asked to draft");
}

#[tokio::test]
async fn the_setup_of_a_chatbot_that_waits_says_so_until_the_answer_builds_it() {
    let db = Database::open_in_memory().unwrap();
    let (agent, _, _) = built(&db, "Buatkan saya chatbot", &[]).await;
    let setup = |db: &Database| crate::chatbot_setup::get_chatbot_setup(db, &agent.id, &|_| false.into()).unwrap();
    assert!(setup(&db).waiting_for_answer, "the screen opens the chat, where the questions are");

    let answer = "Toko Kue Bu Rina, jawab harga dan jam buka dari file PDF, lewat WhatsApp";
    let draft = chatbot_reply("Chatbot Toko Kue Bu Rina", &format!("- job: {JOB_LINE}"));
    said(&db, &agent.id, answer, &[draft]).await;
    assert!(!setup(&db).waiting_for_answer, "built: the setup opens as usual");
}
