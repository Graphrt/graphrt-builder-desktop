//! A question whose answer decides which plugin the agent needs is asked before the agent is built.
//!
//! "Every morning at 8, summarise my inbox and post it to Slack" does not say which mailbox, and "every month, take
//! the data from the CRM and the warehouse" does not say where either is. The builder used to draft the agent
//! anyway, with a pasted input in the place of the source and a message that was written and never sent, and asked
//! in the same reply. An agent that runs on a schedule has nobody to paste anything, and a draft built on a guess is
//! a model call the person pays for and then throws away. So four questions are asked first, and nothing is drafted
//! until they are answered:
//!
//! - where the data comes from, for an agent that runs on a schedule and names no source
//!   ([`super::data_source::Source::Open`]);
//! - which account is read, when several plugins read that kind of thing ([`super::provider_choice`]);
//! - which account sends the email, when several plugins send email (Gmail, Outlook, SMTP) and the job names none
//!   ([`super::provider_choice::email_senders_to_ask`]);
//! - which app sends, when the job reaches out to people and names no app at all ([`super::channels`]). A job
//!   that names an app two plugins cover ("WhatsApp": Web or the Cloud API) is drafted up to its messages and asked
//!   in the reply, as before.
//!
//! The build then saves an agent with no steps, whose chat holds the question, and keeps the request
//! ([`ask`]). The next message of that chat is the answer, whatever it says: the agent is built from the request and
//! the answer ([`Answered`], [`answer_note`]) into the agent that waited. No model is called to ask.
//!
//! A build with knowledge files, an example of the result or example files of the input is not held back: those are
//! indexed, compared or read right after the build, and the questions are asked in its reply as before.
//!
//! A request too thin to build from at all ("Buatkan saya chatbot") waits the same way, with the questions of
//! [`super::vague_request`] ([`Reason::ThinRequest`]).

use serde::{Deserialize, Serialize};

use super::channels::{self, Channel};
use super::data_source::Source;
use super::language::Language;
use super::provider_choice::{self, Choice};
use super::{brief, extract, history, AgentKind, BuildRequest};
use crate::error::AppResult;
use crate::storage::models::{Agent, NewAgent};
use crate::storage::Database;

/// The agent setting that holds the request of an agent that waits for its answer.
const SETTING: &str = "ask_first";
/// Most catalog plugins named as possible sources in the question.
const MAX_SUGGESTED: usize = 4;
/// Starts of operation names that read something from a service.
const READ_VERBS: &[&str] = &["list", "get", "read", "search", "query", "fetch", "find", "export", "run"];
/// Plugins that work on files of this computer: tools of the agent, not a place the data lives in.
const LOCAL_TOOLS: &[&str] = &["duckdb", "excel-csv", "pptx-template", "local-files", "state-store", "ui-render"];

/// The answer the person gave to the questions asked before the build.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Answered {
    /// The agent that waited: the build fills it instead of making a new one.
    pub agent_id: String,
    /// What the app asked.
    pub question: String,
    /// What the person replied.
    pub answer: String,
    /// Whether the person typed the answer, or the app wrote it ("Add agent as a step" on an agent that waits).
    pub origin: super::RequestOrigin,
    /// Why the app asked.
    pub reason: Reason,
}

/// Why a build waits for an answer: it decides what the answer note tells the model.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Reason {
    /// The answer decides a plugin (the source, the account, the app that sends).
    #[default]
    Plugin,
    /// The request says too little to build from ([`super::vague_request`]).
    ThinRequest,
}

/// What an agent that waits for its answer keeps.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub(super) struct Pending {
    pub request: BuildRequest,
    pub question: String,
    /// (agents that waited before this existed were all asked about a plugin)
    #[serde(default)]
    pub reason: Reason,
}

/// What a job leaves open that decides a plugin.
pub(super) struct Open<'a> {
    pub source: Source,
    /// Whether the job asks to run by itself (a schedule in its words).
    pub scheduled: bool,
    pub channels: &'a [Channel],
    pub providers: &'a [Choice],
    /// The plugins that could send the email of a job that does not say from which account
    /// ([`provider_choice::email_senders_to_ask`]).
    pub email_senders: &'a [provider_choice::Provider],
}

/// Whether a build of `request` may be held back for a question: not one that was answered already, not one whose
/// files are indexed or compared right after the build, and not one with example files to read. A job that comes with
/// its example data can be drafted and checked against the request at once (item 375: four jobs with files spent their
/// first turn on "which email account sends it?" and were not checked), and the question is asked in the reply.
pub(super) fn may_hold(request: &BuildRequest) -> bool {
    request.answered.is_none()
        && request.knowledge_files.is_empty()
        && request.expected_files.is_empty()
        && request.example_files.is_empty()
        && request.context_files.is_empty()
}

/// A question of the app without its last sentence about what the draft does meanwhile ("Until you choose, the
/// agent only writes them"): nothing is drafted meanwhile.
fn without_meanwhile(question: String) -> String {
    for mark in [" Sampai kamu", " Until you choose"] {
        if let Some(at) = question.find(mark) {
            return question[..at].trim_end().to_owned();
        }
    }
    question
}

fn source_question(suggested: &[String], language: Language) -> String {
    let fitting = if suggested.is_empty() {
        String::new()
    } else {
        match language {
            Language::Indonesian => format!(" Plugin di katalog yang cocok: {}.", suggested.join(", ")),
            _ => format!(" Plugins of the catalog that fit: {}.", suggested.join(", ")),
        }
    };
    match language {
        Language::Indonesian => format!(
            "Datanya diambil dari mana? Agen ini berjalan sendiri sesuai jadwal, jadi tidak ada yang menempelkan \
             data tiap kali. Pilihan: API, WhatsApp, email (Gmail atau Outlook), file (CSV/Excel), spreadsheet, \
             atau layanan lain. Sebutkan nama layanannya kalau ada (misalnya nama CRM atau database-nya).{fitting}"
        ),
        _ => format!(
            "Where does the data come from? This agent runs by itself on a schedule, so nobody pastes the data each \
             time. Options: an API, WhatsApp, email (Gmail or Outlook), a file (CSV/Excel), a spreadsheet, or \
             another service. Name the service if there is one (the CRM, the database).{fitting}"
        ),
    }
}

/// The questions to ask before building, in the order they decide the agent (where it reads, then where it
/// sends); empty when the job leaves none of them open. `suggested` are the catalog plugins the search found
/// for the job that read from a service ([`suggested_sources`]).
pub(super) fn questions(open: &Open<'_>, suggested: &[String], language: Language) -> Vec<String> {
    let mut asked = Vec::new();
    if open.scheduled && open.source == Source::Open {
        asked.push(source_question(suggested, language));
    }
    asked.extend(provider_choice::fallback_question(open.providers, &[], language).map(without_meanwhile));
    asked.extend(provider_choice::email_sender_question(open.email_senders, language));
    asked.extend(channels::fallback_question(open.channels, &[], language).map(without_meanwhile));
    asked
}

/// Whether [`questions`] would ask where the data comes from (the only question that needs the search).
pub(super) fn asks_the_source(open: &Open<'_>) -> bool {
    open.scheduled && open.source == Source::Open
}

/// The names people know the catalog plugins by that the marketplace search finds for `job` and that read from a
/// service, best first: the options the question about the source can name. Empty when the search finds none.
/// `job` is the description the person typed on New agent: it may go to the marketplace search.
pub(super) async fn suggested_sources(job: &str) -> Vec<String> {
    let query = crate::plugins::plugin_prompt::PluginQuery::Typed(job);
    let outcome = crate::plugins::plugin_prompt::fitting(query, job, MAX_SUGGESTED * 3).await;
    outcome
        .hits
        .iter()
        .filter_map(|hit| hit.entry.as_ref())
        .filter(|entry| !LOCAL_TOOLS.contains(&entry.name.as_str()))
        .filter(|entry| {
            entry.nodes.iter().any(|node| {
                node.kind
                    .split_once('.')
                    .and_then(|(_, operation)| operation.split(['_', '-']).next())
                    .is_some_and(|verb| READ_VERBS.contains(&verb))
            })
        })
        .map(|entry| entry.display_name.clone().unwrap_or_else(|| entry.name.clone()))
        .take(MAX_SUGGESTED)
        .collect()
}

/// What the chat says for `questions`.
pub(super) fn message(questions: &[String], language: Language) -> String {
    let listed: Vec<String> = questions.iter().map(|question| format!("- {question}")).collect();
    match language {
        Language::Indonesian => format!(
            "Sebelum agen ini saya buat, saya perlu jawabanmu dulu, karena jawabannya menentukan plugin yang \
             dipakai:\n\n{}\n\nJawab di sini dan agennya langsung saya buat. Belum ada langkah yang dibuat.",
            listed.join("\n")
        ),
        _ => format!(
            "Before I build this agent I need your answer, because it decides which plugin the agent uses:\n\n{}\n\n\
             Answer here and I build the agent at once. No step has been made yet.",
            listed.join("\n")
        ),
    }
}

/// The progress message of a build that ends with a question.
pub(super) fn done_message(language: Language) -> &'static str {
    match language {
        Language::Indonesian => "Ada pertanyaan sebelum agennya dibuat",
        _ => "A question before the agent is built",
    }
}

/// Saves the agent that waits: no steps yet, the request kept, the question in its chat.
///
/// # Errors
/// Storage errors.
pub(super) fn ask(
    db: &Database,
    request: &BuildRequest,
    kind: AgentKind,
    language: Language,
    questions: &[String],
) -> AppResult<Agent> {
    let name = extract::humanize_name(&extract::name_from_description(request.description.trim()));
    save_waiting(db, request, kind, language, name, message(questions, language), Reason::Plugin)
}

/// [`ask`] for a request too thin to build from ([`super::vague_request`]): its own questions and message, and a
/// plain name in the place of the request's first words.
///
/// # Errors
/// Storage errors.
pub(super) fn ask_about_thin_request(
    db: &Database,
    request: &BuildRequest,
    kind: AgentKind,
    language: Language,
    questions: &[String],
) -> AppResult<Agent> {
    let name = super::vague_request::waiting_name(kind, language).to_owned();
    let question = super::vague_request::message(questions, language);
    save_waiting(db, request, kind, language, name, question, Reason::ThinRequest)
}

fn save_waiting(
    db: &Database,
    request: &BuildRequest,
    kind: AgentKind,
    language: Language,
    name: String,
    question: String,
    reason: Reason,
) -> AppResult<Agent> {
    let description = request.description.trim();
    let agent = db.create_agent(NewAgent {
        flow_yaml: crate::blank_agent::blank_flow_yaml(&name),
        name,
        kind,
        description: description.to_owned(),
    })?;
    let pending =
        Pending { request: BuildRequest { kind: Some(kind), ..request.clone() }, question: question.clone(), reason };
    db.set_agent_setting(&agent.id, SETTING, &serde_json::to_value(&pending).unwrap_or_default())?;
    if let Err(error) = brief::save(db, &agent.id, &brief::Brief::for_new_agent(description, language, None, &[])) {
        log::warn!("could not keep the brief of agent {}: {error}", agent.id);
    }
    history::record_build(db, &agent, &question);
    Ok(agent)
}

/// Whether a workflow document has no step of its own yet (only `start` and `end`).
fn has_no_steps(flow_yaml: &str) -> bool {
    crate::flow::summarize_flow(flow_yaml)
        .map(|summary| summary.steps.iter().all(|step| step.id == "start" || step.id == "end"))
        .unwrap_or(false)
}

/// The request `agent` waits to be built from, when it still waits: it was asked a question before its build
/// and has no step yet. An agent the person gave steps by hand meanwhile no longer waits.
pub(super) fn pending(db: &Database, agent: &Agent) -> Option<Pending> {
    let saved = db.get_agent_setting(&agent.id, SETTING).ok().flatten()?;
    if !has_no_steps(&agent.flow_yaml) {
        forget(db, &agent.id);
        return None;
    }
    serde_json::from_value(saved).ok()
}

/// [`pending`] by id, as a yes or no (the test run of an agent that waits has nothing to run, and a chatbot that
/// waits opens its chat, not its setup: `chatbot_setup::ChatbotSetup::waiting_for_answer`).
pub(crate) fn is_waiting(db: &Database, agent_id: &str) -> bool {
    db.get_agent(agent_id).ok().and_then(|agent| pending(db, &agent)).is_some()
}

/// The agent no longer waits (it was built, or the person made its steps by hand).
pub(super) fn forget(db: &Database, agent_id: &str) {
    if let Err(error) = db.delete_agent_setting(agent_id, SETTING) {
        log::warn!("could not clear the question of agent {agent_id}: {error}");
    }
}

/// The note of the build request that carries the answer to the model.
pub(super) fn answer_note(answered: &Answered) -> String {
    if answered.reason == Reason::ThinRequest {
        return super::vague_request::answer_note(&answered.question, &answered.answer);
    }
    format!(
        "Asked before this build: the app asked the person\n<<<\n{}\n>>>\nand they answered\n<<<\n{}\n>>>\nBuild the \
         agent on that answer. Read the data with a step of the plugin of the service or account they named and send \
         through the app they named (a plugin listed below, installed or not: it then shows in the agent's Needs \
         until it is connected), never with a pasted start input or an `http-request` written by hand when a listed \
         plugin does it. A pasted input is right only when they said they paste it. Do not ask this again; ask only \
         what the answer leaves open.",
        answered.question.trim(),
        answered.answer.trim()
    )
}

/// What the chat says the build after the answer did.
pub(super) fn built_summary(language: Language) -> &'static str {
    match language {
        Language::Indonesian => "Agen dibuat dari jawabanmu",
        _ => "Built the agent from your answer",
    }
}

/// Why the test run of an agent that waits for its answer did not run.
pub(super) fn waiting_reason(language: Language) -> &'static str {
    match language {
        Language::Indonesian => {
            "Agen ini belum punya langkah: jawab dulu pertanyaan di chat, lalu agennya dibuat dan bisa diuji."
        }
        _ => "This agent has no steps yet: answer the question in the chat first, then it is built and can be tested.",
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn open(source: Source, scheduled: bool) -> Open<'static> {
        Open { source, scheduled, channels: &[], providers: &[], email_senders: &[] }
    }

    #[test]
    fn a_scheduled_job_with_no_source_is_asked_where_its_data_comes_from() {
        let asked = questions(&open(Source::Open, true), &["HubSpot".to_owned()], Language::Indonesian);
        let [question] = asked.as_slice() else { panic!("{asked:?}") };
        assert!(question.starts_with("Datanya diambil dari mana?"), "{question}");
        assert!(question.contains("API, WhatsApp, email (Gmail atau Outlook)"), "{question}");
        assert!(question.ends_with("Plugin di katalog yang cocok: HubSpot."), "{question}");
        let english = questions(&open(Source::Open, true), &[], Language::English);
        assert!(english[0].starts_with("Where does the data come from?"), "{english:?}");
        assert!(!english[0].contains("Plugins of the catalog"), "{english:?}");
    }

    #[test]
    fn a_job_a_person_starts_or_one_that_names_its_source_is_not_held_back() {
        assert!(questions(&open(Source::Open, false), &[], Language::English).is_empty());
        assert!(questions(&open(Source::Paste, true), &[], Language::English).is_empty());
        assert!(questions(&open(Source::None, true), &[], Language::English).is_empty());
    }

    #[test]
    fn an_open_sending_channel_is_asked_without_the_sentence_about_the_draft() {
        let channel = |name: &str, title: &str| Channel {
            name: name.to_owned(),
            title: title.to_owned(),
            description: String::new(),
            warning: None,
        };
        let channels = [channel("email", "Email"), channel("slack", "Slack")];
        let asked = questions(
            &Open { source: Source::None, scheduled: false, channels: &channels, providers: &[], email_senders: &[] },
            &[],
            Language::Indonesian,
        );
        assert_eq!(asked, ["Pesannya mau dikirim lewat mana? Pilihan: Email, Slack."]);
    }

    #[test]
    fn the_chat_says_that_nothing_is_built_until_the_answer() {
        let text = message(&["Datanya diambil dari mana?".to_owned()], Language::Indonesian);
        assert!(text.starts_with("Sebelum agen ini saya buat"), "{text}");
        assert!(text.contains("\n- Datanya diambil dari mana?\n"), "{text}");
        assert!(text.ends_with("Belum ada langkah yang dibuat."), "{text}");
    }

    #[test]
    fn an_agent_that_was_asked_waits_until_it_has_steps() {
        let db = Database::open_in_memory().unwrap();
        let request = BuildRequest { description: "Tiap pagi ambil data pesanan".into(), ..Default::default() };
        let agent = ask(&db, &request, AgentKind::Task, Language::Indonesian, &["Dari mana?".to_owned()]).unwrap();
        assert!(is_waiting(&db, &agent.id));
        let kept = pending(&db, &agent).unwrap();
        assert_eq!(kept.request.description, "Tiap pagi ambil data pesanan");
        assert_eq!(kept.request.kind, Some(AgentKind::Task));
        let chat = db.list_builder_messages(&agent.id).unwrap();
        assert!(chat[0].explanation.as_deref().unwrap().contains("- Dari mana?"), "{chat:?}");
        // Steps made by hand in the Nodes view: the agent is the person's now, and the next message is a change.
        let with_steps = include_str!("../../fixtures/flows/simple_answer.yaml");
        let edited = db.update_agent_flow(&agent.id, with_steps, "edited by hand").unwrap();
        assert!(pending(&db, &edited).is_none());
        assert!(!is_waiting(&db, &agent.id));
    }

    #[test]
    fn a_build_with_knowledge_or_an_expected_result_is_not_held_back() {
        let plain = BuildRequest { description: "x".into(), ..Default::default() };
        assert!(may_hold(&plain));
        assert!(!may_hold(&BuildRequest { knowledge_files: vec!["a.pdf".into()], ..plain.clone() }));
        assert!(!may_hold(&BuildRequest { expected_files: vec!["a.pptx".into()], ..plain.clone() }));
        let answered = Answered {
            agent_id: "a".into(),
            question: "q".into(),
            answer: "Gmail".into(),
            origin: super::super::RequestOrigin::Typed,
            reason: Reason::Plugin,
        };
        assert!(!may_hold(&BuildRequest { answered: Some(answered), ..plain }));
    }
}

#[cfg(test)]
mod sender_tests {
    use super::*;
    use crate::agent_builder::provider_choice::{email_sender_question, email_senders_to_ask, facts_of};

    fn senders(job: &str) -> Vec<String> {
        let catalog = crate::plugins::tests::mail_catalog(&[]);
        let operations = crate::plugins::operations::operations_of(&[], Some(&catalog));
        email_senders_to_ask(job, &facts_of(&operations, Some(&catalog))).into_iter().map(|p| p.plugin).collect()
    }

    #[test]
    fn a_job_that_emails_without_an_account_is_asked_which_of_the_email_plugins_sends() {
        let rate =
            "Pantau harga kurs USD ke IDR setiap hari jam 9 dan kirim email ke saya kalau kursnya di atas 16.500.";
        assert_eq!(senders(rate), ["gmail-api", "microsoft-graph", "email"]);
        assert_eq!(senders("Email me a summary of the news every morning"), ["gmail-api", "microsoft-graph", "email"]);
        let catalog = crate::plugins::tests::mail_catalog(&[]);
        let operations = crate::plugins::operations::operations_of(&[], Some(&catalog));
        let asked = email_sender_question(
            &email_senders_to_ask(rate, &facts_of(&operations, Some(&catalog))),
            Language::Indonesian,
        );
        assert_eq!(
            asked.as_deref(),
            Some(
                "Email-nya dikirim dari akun mana? Pilihan: Gmail, Outlook atau Microsoft 365, penyedia lain lewat SMTP."
            )
        );
    }

    #[test]
    fn a_build_that_was_not_held_back_asks_the_account_in_its_reply_unless_the_builder_did() {
        let catalog = crate::plugins::tests::mail_catalog(&[]);
        let operations = crate::plugins::operations::operations_of(&[], Some(&catalog));
        let facts = facts_of(&operations, Some(&catalog));
        let rate =
            "Pantau harga kurs USD ke IDR setiap hari jam 9 dan kirim email ke saya kalau kursnya di atas 16.500.";
        let open = email_senders_to_ask(rate, &facts);
        let asked = provider_choice::sender_fallback_question(&open, &[], Language::Indonesian);
        assert!(asked.is_some_and(|question| question.starts_with("Email-nya dikirim dari akun mana?")));
        let builders_own = vec!["Pakai Gmail atau Outlook untuk mengirim email?".to_owned()];
        assert_eq!(provider_choice::sender_fallback_question(&open, &builders_own, Language::Indonesian), None);
        assert!(provider_choice::sender_note(&open).is_some());
        assert!(provider_choice::sender_note(&[]).is_none());
    }

    #[test]
    fn a_sending_operation_the_plans_leave_out_still_makes_a_plugin_a_sender() {
        // The plans offer no operation of any plugin here (as when a required field is a list): the catalog's node
        // kinds still say who sends email.
        let catalog = crate::plugins::tests::mail_catalog(&[]);
        let facts = crate::agent_builder::provider_choice::with_catalog_kinds(Vec::new(), Some(&catalog));
        let rate =
            "Pantau harga kurs USD ke IDR setiap hari jam 9 dan kirim email ke saya kalau kursnya di atas 16.500.";
        let senders: Vec<String> = email_senders_to_ask(rate, &facts).into_iter().map(|p| p.plugin).collect();
        assert_eq!(senders, ["gmail-api", "microsoft-graph", "email"]);
        assert!(email_senders_to_ask(rate, &[]).is_empty());
    }

    #[test]
    fn a_named_account_a_mailbox_that_is_read_and_a_job_that_sends_no_email_are_not_asked() {
        assert!(senders("Kirim email dari Gmail saya kalau kurs di atas 16.500").is_empty());
        assert!(senders("Summarize important emails and send them to Telegram at 07:00").is_empty());
        assert!(senders("Summarize the notes I paste").is_empty());
        assert!(senders("Send the report to Slack every Monday").is_empty());
    }
}
