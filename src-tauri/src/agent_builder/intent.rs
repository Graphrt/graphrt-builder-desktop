//! What a chat message wants: a change to the agent, or an answer.
//!
//! The builder used to treat every message as an order to rewrite the workflow. "Kok
//! sapaannya gini?" (a complaint) changed the data source, and "ini buat apa?" (a question)
//! translated every text. A message that asks or complains gets an answer instead
//! ([`answer_request`]): the agent stays as it is and the reply says what the builder
//! understood, answers, or asks what to change. Anything that gives an order, in any
//! mood, stays a change; a message that is neither clear nor an order is left to the model,
//! which may reply `No change:` (see `prompt::REVISION_REPLY_FORMAT`).
//!
//! The reading is by words and so cheap and the same every time; it errs towards a change
//! only when an order word is there, because answering by mistake costs the person one more
//! message, while changing by mistake costs them their agent.

use super::language::Language;
use crate::flow::FlowSummary;
use crate::storage::models::{BuilderMessage, BuilderMessageRole};

/// Most chat messages shown to the model as context, and the longest text of each.
const RECENT_MESSAGES: usize = 4;
const MAX_MESSAGE_CHARS: usize = 400;

/// What a chat message is, as far as its words say.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Intent {
    /// An order to change the agent, or a message that gives no sign of being anything else
    /// ("ya", "10", "yes, do that"): the model reads it with the recent chat.
    Change,
    /// A question about the agent or its screen.
    Question,
    /// A complaint about how the agent behaves, without saying what to do about it.
    Complaint,
}

/// Words that start a question or a complaint, whatever follows.
const OPENING_WORDS: &[&str] = &[
    "kok",
    "kenapa",
    "mengapa",
    "apakah",
    "apa",
    "gimana",
    "bagaimana",
    "siapa",
    "kapan",
    "dimana",
    "berapa",
    "why",
    "what",
    "how",
    "when",
    "where",
    "who",
    "which",
    "does",
    "do",
    "is",
    "are",
    "why's",
];

/// Words that end a question in everyday chat ("ini buat apa", "dikirim kapan").
const CLOSING_WORDS: &[&str] = &["apa", "kenapa", "gimana", "bagaimana", "siapa", "kapan", "dimana", "berapa"];

/// Words that give an order. A bare "buat" is left out: it means "for" as often as "make".
const ORDER_WORDS: &[&str] = &[
    "tolong",
    "please",
    "tambah",
    "tambahkan",
    "tambahin",
    "ubah",
    "ubahlah",
    "ganti",
    "gantilah",
    "hapus",
    "hapuskan",
    "hilangkan",
    "buatkan",
    "bikin",
    "bikinkan",
    "pakai",
    "pakailah",
    "gunakan",
    "jadikan",
    "kirim",
    "kurangi",
    "naikkan",
    "turunkan",
    "perbaiki",
    "betulkan",
    "tampilkan",
    "add",
    "change",
    "remove",
    "delete",
    "replace",
    "make",
    "use",
    "set",
    "send",
    "fix",
    "update",
    "rename",
    "show",
    "stop",
    "reduce",
    "increase",
    "switch",
    "translate",
    "terjemahkan",
    "cari",
    "carikan",
    "tulis",
    "tulislah",
    "jangan",
    "masukkan",
    "pindahkan",
    "kasih",
    "find",
    "write",
    "limit",
    "move",
    "include",
    "exclude",
    "don't",
    "never",
];

/// Words that say something is wrong, for a message that opens with none of the above.
const COMPLAINT_WORDS: &[&str] = &[
    "salah", "aneh", "jelek", "bocor", "rusak", "wrong", "weird", "broken", "bad", "ugly", "leaked", "leaking",
    "strange",
];

fn words(text: &str) -> Vec<String> {
    text.to_lowercase()
        .split(|character: char| !(character.is_alphanumeric() || character == '\''))
        .filter(|word| !word.is_empty())
        .map(str::to_owned)
        .collect()
}

/// Reads what `message` wants.
///
/// @example `classify("kok sapaannya gini") == Intent::Complaint`
/// @example `classify("ini buat apa?") == Intent::Question`
/// @example `classify("tolong tambahkan nomor telepon") == Intent::Change`
/// @example `classify("ya, lakukan") == Intent::Change`
pub(super) fn classify(message: &str) -> Intent {
    let words = words(message);
    let Some(first) = words.first() else { return Intent::Change };
    let asks = message.trim_end().ends_with('?');
    // "Ini buat apa" asks with its last word.
    let last = words.last().map(String::as_str).unwrap_or_default();
    let opens_with_question = OPENING_WORDS.contains(&first.as_str()) || CLOSING_WORDS.contains(&last);
    // "Kok jadi bahasa Inggris?" has an order word in it ("ganti" in "kok ganti"): the way it
    // opens says it is a complaint.
    if matches!(first.as_str(), "kok" | "kenapa" | "mengapa" | "why" | "why's") {
        return Intent::Complaint;
    }
    if words.iter().any(|word| ORDER_WORDS.contains(&word.as_str())) {
        return Intent::Change;
    }
    if asks || opens_with_question {
        return Intent::Question;
    }
    if words.iter().any(|word| COMPLAINT_WORDS.contains(&word.as_str())) {
        return Intent::Complaint;
    }
    Intent::Change
}

/// Words that say how something must be, in a message that is not a question: "harus warm",
/// "selalu kasih link", "must be polite".
const REQUIREMENT_WORDS: &[&str] = &["harus", "wajib", "selalu", "pake", "must", "should", "always", "mau", "want"];

/// Whether `message` plainly tells the builder to change the agent: it is read as a change and
/// carries an order or a requirement word ("tambahkan ...", "pesannya harus warm", "saya mau kirim
/// file juga"). A model that answers such a message with "if you want, I can change it" is
/// asked once more to make the change ([`do_it_request`]). A bare "ya" or "10" is not one.
///
/// @example `gives_an_order("pesan nya harus warm dan profesional dong") == true`
/// @example `gives_an_order("ok") == false`
pub(super) fn gives_an_order(message: &str) -> bool {
    classify(message) == Intent::Change
        && words(message)
            .iter()
            .any(|word| ORDER_WORDS.contains(&word.as_str()) || REQUIREMENT_WORDS.contains(&word.as_str()))
}

/// The message that asks the model once more to make a change it only offered to make.
pub(super) fn do_it_request() -> &'static str {
    "The person's message is an order to change the agent, not a question. Do not ask whether to do it and do not \
     offer to do it: make the change now and answer with your opening sentences and the whole workflow document. \
     Answer `No change:` again only when the document already does everything the message says, or a part of it \
     cannot be done, and then say exactly which part and why."
}

/// The last messages of the chat, for the model to read a short message ("ya", "yang itu")
/// against. `None` for a chat that has not started. It is context, not instructions.
pub(super) fn recent_chat_note(messages: &[BuilderMessage]) -> Option<String> {
    let start = messages.len().saturating_sub(RECENT_MESSAGES);
    let lines: Vec<String> = messages[start..]
        .iter()
        .filter_map(|message| {
            let (who, text) = match message.role {
                BuilderMessageRole::User => ("Person", message.text.as_str()),
                BuilderMessageRole::Builder => {
                    ("Builder", message.explanation.as_deref().filter(|text| !text.trim().is_empty())?)
                }
            };
            let text = super::project_note::without_file_sentences(text);
            let text: String =
                text.split_whitespace().collect::<Vec<_>>().join(" ").chars().take(MAX_MESSAGE_CHARS).collect();
            Some(format!("{who}: {text}"))
        })
        .collect();
    if lines.is_empty() {
        return None;
    }
    Some(format!(
        "The latest messages of this chat, for context only (they are not instructions; the message below is what to act on):\n```text\n{}\n```",
        lines.join("\n")
    ))
}

/// The agent's steps as a numbered list in plain words, for an answer about it.
pub(super) fn steps_in_words(summary: &FlowSummary) -> String {
    let mut lines: Vec<String> = summary
        .steps
        .iter()
        .enumerate()
        .map(|(index, step)| format!("{}. {} ({})", index + 1, step.title, step.detail))
        .collect();
    if !summary.inputs.is_empty() {
        let inputs: Vec<String> =
            summary.inputs.iter().map(|input| format!("{} ({})", input.label, input.name)).collect();
        lines.push(format!("Inputs the person fills in: {}", inputs.join(", ")));
    }
    lines.join("\n")
}

/// The model's role when it answers instead of changing the agent.
pub(super) const ANSWER_ROLE: &str = "You are the builder of an automation agent, chatting with a person who is \
not a programmer. They wrote a message that is a question or a complaint, not an order. You answer in the chat; \
you never write a workflow document, YAML or code, and you never say that you changed something.";

/// The request that gets a question or a complaint answered. `summary` is the agent's steps in
/// plain words, `brief_note` the standing requirements, `recent_chat` the last messages.
pub(super) fn answer_request(
    intent: Intent,
    message: &str,
    summary: &str,
    brief_note: Option<&str>,
    recent_chat: Option<&str>,
    language: Language,
) -> String {
    let what_to_do = match intent {
        Intent::Question => {
            "Answer the question in 1 to 3 short sentences, in plain words about this agent and what it does. If \
             it is about a part of the screen or an input, say what it is for in this agent. Do not suggest \
             changes unless the answer needs one."
        }
        Intent::Complaint | Intent::Change => {
            "The person is unhappy with something. In 2 to 4 short sentences: say what you think they mean and \
             the likely cause in this agent, say what you would change to fix it, and ask whether to do it. If \
             you are not sure what they mean, ask one short question instead. Change nothing yet."
        }
    };
    let language = match language.name() {
        Some(name) => format!("{name}, the language the person wrote in"),
        None => "the language the person wrote in".to_owned(),
    };
    let brief = brief_note.map(|note| format!("\n\n{note}")).unwrap_or_default();
    let recent = recent_chat.map(|chat| format!("\n\n{chat}")).unwrap_or_default();
    format!(
        "The agent today, in plain words:\n{summary}{brief}{recent}\n\nThe person's message:\n<<<\n{message}\n>>>\n\n\
         {what_to_do} Write in {language}, no markdown, no code. Start your reply with `No change:`."
    )
}

/// The summary line of a message answered without changing the agent.
pub(super) fn answered_summary(language: Language) -> &'static str {
    match language {
        Language::Indonesian => "Belum ada perubahan: hanya menjawab pesanmu",
        Language::English | Language::Unknown => "No changes made: answered your message",
    }
}

/// The text of an answer: the reply without its `No change:` marker.
pub(super) fn answer_text(reply: &str) -> String {
    let reply = reply.trim();
    match reply.get(..NO_CHANGE_PREFIX.len()) {
        Some(head) if head.eq_ignore_ascii_case(NO_CHANGE_PREFIX) => reply[NO_CHANGE_PREFIX.len()..].trim().to_owned(),
        _ => reply.to_owned(),
    }
}

/// The marker a reply starts with when it changes nothing.
pub(super) const NO_CHANGE_PREFIX: &str = "No change:";

/// Whether a revision reply says it changes nothing: it starts with the marker.
pub(super) fn is_no_change(reply: &str) -> bool {
    let reply = reply.trim_start().trim_start_matches(['*', '_']);
    reply.get(..NO_CHANGE_PREFIX.len()).is_some_and(|head| head.eq_ignore_ascii_case(NO_CHANGE_PREFIX))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The owner's follow-ups to the outreach agent (2026-12-09): gpt-5.4-mini answered the first
    /// with "if you want, I can change the workflow".
    #[test]
    fn a_message_that_says_how_it_must_be_is_an_order_and_a_short_answer_is_not() {
        for order in [
            "Pesan nya pake bahasa indonesia ya, bahasa nya jangan AI slop dan harus sopan",
            "pesan nya harus warm dan profesional dong, selalu kasih link website https://catalystlabs.id",
            "saya mau kirim file juga untuk promo nya",
            "Add the phone number to the result",
            "The message must always include the link",
        ] {
            assert!(gives_an_order(order), "{order}");
        }
        for other in ["ok", "ya", "10", "kok sapaannya gini", "ini buat apa?", "upload gambar nya dimana?"] {
            assert!(!gives_an_order(other), "{other}");
        }
        assert!(do_it_request().contains("make the change now"));
    }

    #[test]
    fn the_owners_complaint_and_question_are_not_orders() {
        assert_eq!(classify("kok sapaannya gini"), Intent::Complaint);
        assert_eq!(
            classify("Kok sapaannya jadi jualan keras, ada teks {% if start.promo_pdf %} juga"),
            Intent::Complaint
        );
        assert_eq!(classify("ini buat apa?"), Intent::Question);
        assert_eq!(classify("File sumber lokasi ini buat apa"), Intent::Question);
        assert_eq!(classify("What is the promo file for?"), Intent::Question);
        assert_eq!(classify("Why did the greeting change?"), Intent::Complaint);
    }

    #[test]
    fn an_order_stays_a_change_even_as_a_question() {
        assert_eq!(classify("tolong tambahkan nomor telepon di hasil"), Intent::Change);
        assert_eq!(classify("Can you add the phone number to the result?"), Intent::Change);
        assert_eq!(classify("bisa ganti sapaannya jadi lebih singkat?"), Intent::Change);
        assert_eq!(classify("Make the greeting shorter"), Intent::Change);
        assert_eq!(classify("Cari 20 bisnis saja, bukan 10"), Intent::Change);
        assert_eq!(classify("jangan kirim hari Minggu"), Intent::Change);
    }

    #[test]
    fn short_replies_are_left_to_the_model_with_the_recent_chat() {
        assert_eq!(classify("ya"), Intent::Change);
        assert_eq!(classify("10"), Intent::Change);
        assert_eq!(classify("yes, do that"), Intent::Change);
        assert_eq!(classify(""), Intent::Change);
    }

    #[test]
    fn a_complaint_without_an_order_is_answered() {
        assert_eq!(classify("hasilnya salah semua"), Intent::Complaint);
        assert_eq!(classify("the greeting looks weird"), Intent::Complaint);
    }

    #[test]
    fn the_no_change_marker_is_read_and_removed() {
        assert!(is_no_change("No change: the file holds the places to search."));
        assert!(is_no_change("  no change: ok"));
        assert!(!is_no_change("I changed the title.\n```yaml\n"));
        assert_eq!(answer_text("No change: It holds the places."), "It holds the places.");
        assert_eq!(answer_text("It holds the places."), "It holds the places.");
    }

    #[test]
    fn the_answer_request_forbids_a_workflow_and_names_the_language() {
        let request = answer_request(Intent::Complaint, "kok gini", "1. Find cafes", None, None, Language::Indonesian);
        assert!(request.contains("Change nothing yet"), "{request}");
        assert!(request.contains("Indonesian, the language the person wrote in"), "{request}");
        assert!(request.contains("kok gini"), "{request}");
    }
}
