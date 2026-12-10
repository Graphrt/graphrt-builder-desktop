//! Whole chats with a scripted model about which account an agent reads from: the question,
//! the answer, and what stays for later changes. No real model is called.

use std::sync::Arc;

use graphrt_llm::mock::MockModel;

use super::*;

const SIMPLE_ANSWER: &str = include_str!("../../fixtures/flows/simple_answer.yaml");

const OWNER_JOB: &str = "Summarize important emails and send them to Telegram at 07:00";

fn builder_replaying(replies: &[String]) -> (Arc<MockModel>, BuilderModel) {
    let mock = Arc::new(MockModel::new(replies.iter().map(|reply| MockModel::text(reply)).collect()));
    let builder = BuilderModel {
        model: mock.clone(),
        choice: ModelChoice { provider: ModelProvider::Anthropic, name: "claude-haiku-4-5".into() },
        available_providers: vec!["openai".into(), "anthropic".into()],
    };
    (mock, builder)
}

fn draft_reply(title: &str) -> String {
    let flow = SIMPLE_ANSWER.replace("title: Answer the question", &format!("title: {title}"));
    format!("This agent summarizes emails.\nAgent name: Email summary\n```yaml\n{flow}```\n")
}

/// Builds `job` against the mail catalog restricted to `only` (all of it when empty); returns
/// the agent, the first chat reply and the request the model got (empty when the app asked first and
/// the model was not called, [`ask_first`]).
async fn built(db: &Database, job: &str, only: &[&str]) -> (Agent, String, String) {
    let _lock = crate::plugins::tests::ACTIVE_SNAPSHOT_LOCK.lock().await;
    crate::plugins::active::publish_catalog(Some(Arc::new(crate::plugins::tests::mail_catalog(only))));
    let (mock, builder) = builder_replaying(&[draft_reply("Summarize emails")]);
    let request = BuildRequest { description: job.into(), kind: Some(AgentKind::Task), ..Default::default() };
    let agent = build_agent_with_model(db, &builder, request, &|_| {}).await.unwrap();
    crate::plugins::active::publish_catalog(None);
    let reply = db.list_builder_messages(&agent.id).unwrap().last().and_then(|m| m.explanation.clone()).unwrap();
    let model_request = mock.requests().first().map(|request| request.messages[1].text()).unwrap_or_default();
    (agent, reply, model_request)
}

/// One revision against the full mail catalog; returns the result and the model's request, if it was asked.
async fn revised(db: &Database, agent_id: &str, instruction: &str) -> (RevisionResult, Option<String>) {
    let _lock = crate::plugins::tests::ACTIVE_SNAPSHOT_LOCK.lock().await;
    crate::plugins::active::publish_catalog(Some(Arc::new(crate::plugins::tests::mail_catalog(&[]))));
    let (mock, builder) = builder_replaying(&[draft_reply(&format!("Step for {instruction}"))]);
    let result = revise_agent_with_model(db, &builder, agent_id, instruction, &|_| {}).await.unwrap();
    crate::plugins::active::publish_catalog(None);
    let asked = mock.requests().first().map(|request| request.messages[1].text());
    (result, asked)
}

fn saved_provider(db: &Database, agent_id: &str) -> Option<String> {
    let value = db.get_agent_setting(agent_id, brief::SETTING_KEY).unwrap()?;
    let brief: brief::Brief = serde_json::from_value(value).unwrap();
    brief.items.iter().find(|item| item.key == "provider").map(|item| item.text.clone())
}

#[tokio::test]
async fn email_without_a_provider_asks_with_the_options_the_catalog_has() {
    let db = Database::open_in_memory().unwrap();
    let (_, reply, model_request) = built(&db, OWNER_JOB, &[]).await;

    // The account decides the plugin: it is asked before anything is drafted, and no model is called to ask.
    assert!(reply.starts_with("Before I build this agent I need your answer"), "{reply}");
    assert!(reply.contains("Which email account should the agent read from?"), "{reply}");
    for option in ["Gmail", "Outlook or Microsoft 365", "another provider over IMAP"] {
        assert!(reply.contains(option), "{reply}");
    }
    assert!(!reply.contains("SMTP") && !reply.contains("Until you choose"), "{reply}");
    assert_eq!(model_request, "", "no draft before the answer");
}

#[tokio::test]
async fn the_question_is_in_the_language_of_the_job() {
    let db = Database::open_in_memory().unwrap();
    let (_, reply, _) = built(&db, "Rangkum email penting setiap pagi jam 7 lalu kirim ke Telegram", &[]).await;

    assert!(reply.contains("Email-nya dibaca dari akun mana?"), "{reply}");
}

#[tokio::test]
async fn a_named_provider_is_used_without_a_question() {
    let db = Database::open_in_memory().unwrap();
    let (_, reply, model_request) =
        built(&db, "Summarize important Gmail emails and send them to Telegram at 07:00", &[]).await;

    assert!(!reply.contains("Which email account"), "{reply}");
    assert!(model_request.contains("the job names Gmail"), "{model_request}");
    assert!(model_request.contains("plugin `gmail-api`"), "{model_request}");
    assert!(!model_request.contains("Provider (email): the job does not say"), "{model_request}");
}

#[tokio::test]
async fn one_plugin_that_fits_is_used_without_a_question() {
    let db = Database::open_in_memory().unwrap();
    let (_, reply, model_request) = built(&db, OWNER_JOB, &["gmail-api", "telegram-bot"]).await;

    assert!(!reply.contains("Which email account"), "{reply}");
    assert!(!model_request.contains("Provider (email)"), "{model_request}");
}

#[tokio::test]
async fn sending_by_email_is_not_a_question_about_which_account_to_read() {
    let db = Database::open_in_memory().unwrap();
    let (_, reply, model_request) = built(&db, "Summarize the weather and send it to my email at 07:00", &[]).await;

    assert!(!reply.contains("Which email account should the agent read from"), "{reply}");
    // Which account sends is its own question, asked before the draft: Gmail, Outlook and SMTP all send email.
    assert!(reply.contains("Which email account should send it? Options: Gmail, Outlook or Microsoft 365"), "{reply}");
    assert_eq!(model_request, "", "no draft before the answer");
}

#[tokio::test]
async fn the_answer_is_used_kept_in_the_brief_and_never_asked_again() {
    let db = Database::open_in_memory().unwrap();
    let (agent, reply, _) = built(&db, OWNER_JOB, &[]).await;
    assert!(reply.contains("Which email account"), "{reply}");
    assert_eq!(saved_provider(&db, &agent.id), None);

    // The answer builds the agent that waited, with the plugin of the account the person named.
    let (answered, asked) = revised(&db, &agent.id, "Gmail").await;
    let asked = asked.expect("the answer is the build the model drafts");
    assert!(asked.contains("and they answered\n<<<\nGmail\n>>>"), "{asked}");
    assert!(asked.contains("the job names Gmail") && asked.contains("plugin `gmail-api`"), "{asked}");
    assert_eq!(answered.summary, "Built the agent from your answer");
    assert_eq!(answered.agent.id, agent.id);
    assert!(!answered.changed_step_ids.is_empty());
    assert_eq!(saved_provider(&db, &agent.id).as_deref(), Some("email: Gmail (plugin `gmail-api`)"));

    // A later change keeps the choice in front of the model and does not ask again.
    let (later, asked) = revised(&db, &agent.id, "Also read my emails every hour and keep the summary short").await;
    let asked = asked.expect("a change, not a question");
    assert!(!later.explanation.contains("Which email account"), "{}", later.explanation);
    assert!(asked.contains("email: Gmail (plugin `gmail-api`)"), "{asked}");
    assert_eq!(saved_provider(&db, &agent.id).as_deref(), Some("email: Gmail (plugin `gmail-api`)"));
}

#[tokio::test]
async fn an_answer_that_names_no_provider_changes_nothing_in_the_brief() {
    let db = Database::open_in_memory().unwrap();
    let (agent, _, _) = built(&db, OWNER_JOB, &[]).await;

    let (_, asked) = revised(&db, &agent.id, "Make the summary shorter").await;

    // The message is the answer to the question asked before the build: the agent is built, with no account chosen.
    let asked = asked.expect("the build");
    assert!(!asked.contains("the person chose") && !asked.contains("the job names"), "no provider was chosen");
    assert_eq!(saved_provider(&db, &agent.id), None);
}

#[tokio::test]
async fn a_change_that_starts_reading_email_asks_first_and_changes_nothing() {
    let db = Database::open_in_memory().unwrap();
    let (agent, _, _) = built(&db, "Write a weather note every morning", &[]).await;

    let (asked, model_request) = revised(&db, &agent.id, "Also check my inbox for invoices").await;

    assert!(asked.explanation.starts_with("Which email account"), "{}", asked.explanation);
    assert!(asked.changed_step_ids.is_empty());
    assert!(model_request.is_none(), "the model is not called before the person chooses");
}
