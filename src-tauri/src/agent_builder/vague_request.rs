//! A request too thin to build from is asked about before anything is drafted.
//!
//! "Buatkan saya chatbot" says which kind of agent and nothing else. The builder used to draft one anyway: the
//! model made up a business ("Chatbot Toko Sederhana"), the chatbot's setup showed the raw request as what it
//! should do, and the person had a chatbot that answered for a shop they do not have (item 367). A draft built on
//! a guess is a model call the person pays for and then throws away, so a thin request is asked first, through the
//! same path as the questions that decide a plugin ([`super::ask_first`]): the agent waits with no steps, its chat
//! holds the questions, and the next message builds it from the request and the answer.
//!
//! What is thin is measured the same way for every kind of agent: fewer than `min_job_words` of the request's words
//! say something about the job (a chatbot needs three, other kinds two). Which words say nothing (asking, who asks, articles, the kind of agent) is a list in
//! `vague_request.yaml`, not code; so are the questions each kind is asked (a chatbot: the business, what it
//! answers, where its answers come from, where customers chat). No model is called.

use std::sync::OnceLock;

use serde::Deserialize;

use super::language::Language;
use super::BuildRequest;
use crate::storage::models::AgentKind;

const RULES: &str = include_str!("vague_request.yaml");

#[derive(Debug, Deserialize)]
struct Rules {
    min_job_words: PerKind<usize>,
    says_nothing: Vec<String>,
    questions: PerKind<Vec<Question>>,
}

/// A chatbot's value, and the one of every other kind.
#[derive(Debug, Deserialize)]
struct PerKind<T> {
    chatbot: T,
    default: T,
}

impl<T> PerKind<T> {
    fn of(&self, kind: AgentKind) -> &T {
        match kind {
            AgentKind::Chatbot => &self.chatbot,
            AgentKind::Task | AgentKind::Chain | AgentKind::Team => &self.default,
        }
    }
}

#[derive(Debug, Deserialize)]
struct Question {
    en: String,
    id: String,
}

fn rules() -> Option<&'static Rules> {
    static PARSED: OnceLock<Option<Rules>> = OnceLock::new();
    PARSED
        .get_or_init(|| match serde_saphyr::from_str::<Rules>(RULES) {
            Ok(parsed) => Some(parsed),
            Err(error) => {
                log::error!("vague_request.yaml is not valid: {error}");
                None
            }
        })
        .as_ref()
}

/// The words of `description` that say something about the job, in order.
fn job_words(description: &str, rules: &Rules) -> Vec<String> {
    description
        .to_lowercase()
        .split(|character: char| !character.is_alphanumeric())
        .filter(|word| word.chars().count() > 1 || word.chars().all(|character| character.is_ascii_digit()))
        .filter(|word| !rules.says_nothing.iter().any(|nothing| nothing == word))
        .map(str::to_owned)
        .collect()
}

/// Whether `description` is too thin to build an agent of `kind` from: it names the kind of agent, or asks for
/// one, and says (almost) nothing about the job.
pub(super) fn is_thin(description: &str, kind: AgentKind) -> bool {
    let Some(rules) = rules() else { return false };
    job_words(description, rules).len() < *rules.min_job_words.of(kind)
}

/// Whether a build of `request` is held back for [`questions`]: its request is thin and no file it came with says
/// what the job is (example inputs and background files are read as part of the job).
pub(super) fn holds(request: &BuildRequest, kind: AgentKind) -> bool {
    request.example_files.is_empty() && request.context_files.is_empty() && is_thin(&request.description, kind)
}

/// The questions a thin request of `kind` is asked, in `language` (English unless it is Indonesian).
pub(super) fn questions(kind: AgentKind, language: Language) -> Vec<String> {
    let Some(rules) = rules() else { return Vec::new() };
    rules
        .questions
        .of(kind)
        .iter()
        .map(|question| match language {
            Language::Indonesian => question.id.clone(),
            _ => question.en.clone(),
        })
        .collect()
}

/// The name of an agent that waits for the answer to a thin request: the request has no name in it ("Buatkan
/// Saya Chatbot" is not a name), and the build after the answer names it.
pub(super) fn waiting_name(kind: AgentKind, language: Language) -> &'static str {
    match (kind, language) {
        (AgentKind::Chatbot, Language::Indonesian) => "Chatbot baru",
        (AgentKind::Chatbot, _) => "New chatbot",
        (_, Language::Indonesian) => "Agen baru",
        _ => "New agent",
    }
}

/// What the chat says before the questions of a thin request.
pub(super) fn message(questions: &[String], language: Language) -> String {
    let listed: Vec<String> = questions.iter().map(|question| format!("- {question}")).collect();
    match language {
        Language::Indonesian => format!(
            "Sebelum agen ini saya buat, saya perlu tahu lebih banyak, supaya tidak menebak:\n\n{}\n\nJawab di sini \
             (boleh sekaligus dalam satu pesan) dan agennya langsung saya buat. Belum ada langkah yang dibuat.",
            listed.join("\n")
        ),
        _ => format!(
            "Before I build this agent I need to know a bit more, so I do not guess:\n\n{}\n\nAnswer here (all in one \
             message is fine) and I build the agent at once. No step has been made yet.",
            listed.join("\n")
        ),
    }
}

/// The note of the build request that carries the answer to a thin request to the model.
pub(super) fn answer_note(question: &str, answer: &str) -> String {
    format!(
        "Asked before this build: the request was too short to build from, so the app asked the person\n<<<\n{}\n>>>\n\
         and they answered\n<<<\n{}\n>>>\nBuild the agent from the request and that answer. Use only the business, \
         products, topics, sources and facts they gave: never make up a business name, products, prices or facts. \
         What the answer leaves open gets a sensible default and is asked under Questions; do not ask again what \
         they answered.",
        question.trim(),
        answer.trim()
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_rules_file_is_valid() {
        let rules = rules().expect("vague_request.yaml parses");
        assert!(rules.min_job_words.chatbot > 0 && rules.min_job_words.default > 0);
        assert_eq!(rules.questions.chatbot.len(), 4);
        assert!(!rules.questions.default.is_empty());
    }

    #[test]
    fn a_request_that_only_names_the_kind_is_thin_whatever_the_kind() {
        for description in [
            "Buatkan saya chatbot",
            "buatkan saya chatbot ya kak",
            "Tolong bikinin bot",
            "Make me a chatbot",
            "I want an AI assistant",
            "Buat agen",
            "Create a team of agents",
            "Please build me a simple workflow",
            "hi",
        ] {
            for kind in [AgentKind::Chatbot, AgentKind::Task, AgentKind::Team] {
                assert!(is_thin(description, kind), "{description} ({kind:?})");
            }
        }
        // A chatbot with only its business named still leaves what it answers to a guess.
        assert!(is_thin("Buatkan chatbot untuk toko kue", AgentKind::Chatbot));
        assert!(is_thin("A chatbot for my bakery's website", AgentKind::Chatbot));
    }

    #[test]
    fn a_request_that_says_what_the_job_is_is_not_thin() {
        for description in [
            "Summarize my inbox every morning",
            "Answer questions about our opening hours",
            "Buatkan chatbot untuk toko kue saya yang menjawab harga dan jam buka",
            "Chatbot WhatsApp untuk klinik gigi, jawab jadwal dokter dari file PDF",
            "Find cafes in Bandar Lampung on Google Maps and list their phone numbers",
            "Tiap pagi ambil data pesanan dari Google Sheets",
        ] {
            assert!(!is_thin(description, AgentKind::Chatbot), "{description}");
        }
        // A task with a verb and what it works on is a job.
        for description in ["Summarize my notes", "Qualify my leads", "Write a reply", "Email an offer"] {
            assert!(!is_thin(description, AgentKind::Task), "{description}");
        }
    }

    #[test]
    fn a_thin_request_with_files_that_say_the_job_is_not_held() {
        let thin = BuildRequest { description: "Buatkan saya agen".into(), ..Default::default() };
        assert!(holds(&thin, AgentKind::Task));
        assert!(!holds(&BuildRequest { example_files: vec!["sales.csv".into()], ..thin.clone() }, AgentKind::Task));
        assert!(!holds(&BuildRequest { context_files: vec!["brief.docx".into()], ..thin }, AgentKind::Task));
    }

    #[test]
    fn a_chatbot_is_asked_the_business_the_topics_the_knowledge_and_the_channel() {
        let asked = questions(AgentKind::Chatbot, Language::Indonesian);
        let [business, topics, knowledge, channel] = asked.as_slice() else { panic!("{asked:?}") };
        assert!(business.starts_with("Usaha kamu apa"), "{business}");
        assert!(topics.starts_with("Chatbot-nya menjawab soal apa"), "{topics}");
        assert!(knowledge.contains("file") && knowledge.contains("website"), "{knowledge}");
        assert!(channel.contains("WhatsApp") && channel.contains("Telegram"), "{channel}");
        let english = questions(AgentKind::Chatbot, Language::Unknown);
        assert!(english[0].starts_with("What is your business"), "{english:?}");
    }

    #[test]
    fn other_kinds_are_asked_the_job_the_data_the_result_and_when() {
        for kind in [AgentKind::Task, AgentKind::Chain, AgentKind::Team] {
            let asked = questions(kind, Language::English);
            assert_eq!(asked.len(), 4, "{asked:?}");
            assert!(asked[0].starts_with("What should the agent do"), "{asked:?}");
            assert!(asked[3].starts_with("When does it run"), "{asked:?}");
        }
    }

    #[test]
    fn the_chat_says_nothing_is_built_until_the_answer() {
        let text = message(&["Usaha kamu apa?".to_owned()], Language::Indonesian);
        assert!(text.starts_with("Sebelum agen ini saya buat"), "{text}");
        assert!(text.contains("\n- Usaha kamu apa?\n"), "{text}");
        assert!(text.ends_with("Belum ada langkah yang dibuat."), "{text}");
        assert!(!text.contains("plugin"), "a thin request is not about a plugin: {text}");
    }

    #[test]
    fn the_answer_note_forbids_a_made_up_business() {
        let note = answer_note("- Usaha kamu apa?", "Toko kue Bu Rina");
        assert!(note.contains("and they answered\n<<<\nToko kue Bu Rina\n>>>"), "{note}");
        assert!(note.contains("never make up a business name"), "{note}");
    }
}
