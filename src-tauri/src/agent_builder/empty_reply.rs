//! A reply with no words is never shown as it is.
//!
//! Seen with gpt-5.4-mini in the outreach retest (2026-12-09): a follow-up changed five steps and
//! the reply next to the app's summary line was empty, so the person saw a change and no word about
//! it. A reply can also end up empty after the app took out sentences the document does not bear
//! out ([`super::reply_claims`]). Either way the person is owed the sentences:
//!
//! 1. after a change, the model is asked once more, for the sentences alone (no document), in the
//!    person's language;
//! 2. when that answer is empty too, or the call fails, the app says what changed itself, from
//!    the list of changed steps it already has. A new agent with no word about it gets the app's
//!    sentence with its steps at once.
//!
//! The empty reply and which of the two filled it are logged.

use graphrt_llm::{ChatRequest, Message};

use super::language::Language;
use super::BuilderModel;

/// Room for a few sentences and for the thinking some models do first: a small cap is spent
/// by the thinking and the text comes back empty again.
const MAX_TOKENS: u32 = 1500;

const ROLE: &str = "You build automation agents for people who are not programmers. You just made or changed an \
agent as the person asked, but your reply had no words. Say what you did, in plain words.";

/// Whether `explanation` says nothing a person can read (empty, or only marks and spaces).
///
/// @example `""`, `"  \n"` and `"..."` are wordless; `"Done."` is not.
pub(super) fn is_wordless(explanation: &str) -> bool {
    !explanation.chars().any(char::is_alphanumeric)
}

fn request(asked: &str, made: &str, language: Language) -> String {
    let language = language.name().unwrap_or("the language of the request");
    format!(
        "What the person asked:\n<<<\n{asked}\n>>>\n\nWhat the app sees in the document now:\n{made}\n\nWrite to the \
         person in {language}, in 2 or 3 short sentences without markdown, code, YAML or step ids: what the agent \
         does now or what you changed, as the lines above say it. Claim nothing they do not say."
    )
}

/// What the reply is about: a new agent, or a change to one.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Made {
    Agent,
    Change,
}

/// What the app says by itself when the model has no words either.
///
/// @example `fallback(Made::Change, "Changed 2 steps: Write, Send", Language::Indonesian)` is
/// "Perubahan yang Anda minta sudah dibuat. Changed 2 steps: Write, Send."
pub(super) fn fallback(kind: Made, made: &str, language: Language) -> String {
    let opening = match (kind, language) {
        (Made::Change, Language::Indonesian) => "Perubahan yang Anda minta sudah dibuat.",
        (Made::Change, _) => "I made the change you asked for.",
        (Made::Agent, Language::Indonesian) => "Agennya sudah dibuat.",
        (Made::Agent, _) => "The agent is built.",
    };
    let made = made.trim().trim_end_matches('.');
    if made.is_empty() {
        opening.to_owned()
    } else {
        format!("{opening} {made}.")
    }
}

/// The sentences for a reply that had none: the model's, asked once more, or the app's own.
/// `asked` is the person's message, `made` what the app knows was made (the changed steps).
pub(super) async fn words_for(
    builder: &BuilderModel,
    kind: Made,
    asked: &str,
    made: &str,
    language: Language,
) -> String {
    log::warn!("the builder's reply had no words next to a document; asking for the sentences alone");
    let messages = vec![Message::system(ROLE), Message::user(request(asked, made, language))];
    let chat = ChatRequest::new(builder.choice.name.clone(), messages).with_max_tokens(MAX_TOKENS);
    let answer = match builder.model.chat(chat).await {
        Ok(stream) => graphrt_llm::collect(stream, |_| {}).await,
        Err(error) => Err(error),
    };
    match answer {
        Ok(response) if !is_wordless(&response.text) => response.text.trim().to_owned(),
        Ok(_) => {
            log::warn!("the model had no words the second time either: the app says what changed");
            fallback(kind, made, language)
        }
        Err(error) => {
            log::warn!("could not ask the model for the sentences of its reply: {error}");
            fallback(kind, made, language)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_a_reply_with_no_letter_or_digit_is_wordless() {
        for text in ["", "  \n\t", "...", "—"] {
            assert!(is_wordless(text), "{text:?}");
        }
        for text in ["Done.", "Sudah.", "2"] {
            assert!(!is_wordless(text), "{text:?}");
        }
    }

    #[test]
    fn the_app_says_what_changed_in_the_language_of_the_person() {
        assert_eq!(
            fallback(Made::Change, "Changed 2 steps: Write, Send", Language::Indonesian),
            "Perubahan yang Anda minta sudah dibuat. Changed 2 steps: Write, Send."
        );
        assert_eq!(fallback(Made::Change, " ", Language::English), "I made the change you asked for.");
        assert_eq!(
            fallback(Made::Agent, "Steps: Find, Send", Language::English),
            "The agent is built. Steps: Find, Send."
        );
    }

    #[test]
    fn the_request_carries_the_message_the_changes_and_the_language() {
        let text = request("tambah jeda", "Changed 1 step: Tunggu", Language::Indonesian);
        assert!(text.contains("tambah jeda") && text.contains("Changed 1 step: Tunggu"), "{text}");
        assert!(text.contains("in Indonesian"), "{text}");
    }
}
