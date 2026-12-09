//! What the reply of a change says, cleaned before the person reads it.
//!
//! - A change that left the document as it was does not describe a change. Round 19's fifth turn ("Add Vietnam ...")
//!   came back with the same document and a reply that said "I changed the report so it covers several markets at once.
//!   A new check stops the run ...". The model's prose is replaced by one true sentence (`reply_text.yaml`); the lines
//!   the app reads back (questions, trust buttons) and the sentences the app adds later stay. An answer that starts
//!   `No change:` is the model answering a question and is kept as written.
//! - A numbered list with no text in it ("Two questions: 1. 2.") is an enumeration the questions were taken out of: the
//!   sentence that leads into it goes with it.

use std::sync::OnceLock;

use regex::Regex;
use serde::Deserialize;

use super::language::Language;

#[derive(Debug, Deserialize)]
struct Words {
    nothing_changed: String,
    already_one: String,
    already_many: String,
    cannot_one: String,
    cannot_many: String,
}

#[derive(Debug, Deserialize)]
struct Texts {
    en: Words,
    id: Words,
}

fn words(language: Language) -> &'static Words {
    static PARSED: OnceLock<Texts> = OnceLock::new();
    let texts = PARSED.get_or_init(|| {
        serde_saphyr::from_str::<Texts>(include_str!("reply_text.yaml")).expect("reply_text.yaml is valid")
    });
    if language == Language::Indonesian {
        &texts.id
    } else {
        &texts.en
    }
}

/// `text` without the numbered items that have no text (`1. 2.`) and the sentence that leads into them.
pub(super) fn drop_empty_enumeration(text: &str) -> String {
    static EMPTY: OnceLock<Option<Regex>> = OnceLock::new();
    let Some(empty) = EMPTY.get_or_init(|| Regex::new(r"(?:\b\d{1,2}\.[ \t]*){2,}").ok()).as_ref() else {
        return text.to_owned();
    };
    let mut cleaned = text.to_owned();
    // The match must end the sentence: the next thing is a capital or the end, not words of an item.
    while let Some(found) = empty.find(&cleaned) {
        let after = cleaned[found.end()..].trim_start();
        let item_follows = after.chars().next().is_some_and(|next| next.is_lowercase() || next.is_ascii_digit());
        if item_follows {
            break;
        }
        let before = &cleaned[..found.start()];
        // The sentence that leads into the list starts after the last full stop (or line) before it.
        let lead = before.trim_end().trim_end_matches(':').rfind(['\n', '.', '!', '?']).map_or(0, |at| at + 1);
        let kept = before[..lead].trim_end();
        let rest = cleaned[found.end()..].trim_start();
        cleaned = if kept.is_empty() || rest.is_empty() { format!("{kept}{rest}") } else { format!("{kept} {rest}") };
    }
    cleaned
}

/// The explanation of a change that did not change the document: the model's prose is one honest sentence, the lines
/// the app reads back stay.
///
/// A message that adds a name (a country) says so: the name is already in the agent, or no step has a place to add it to.
/// Round 21 (turn 5 of p2): "Add Vietnam to the countries" came back with a sentence about steps only.
fn names_sentence(change: &str, document: &str, language: Language) -> Option<String> {
    let names = super::reply_claims::requested_names(change);
    if names.is_empty() {
        return None;
    }
    let lowered = document.to_lowercase();
    let is_there = |name: &String| {
        let code = super::filter_change::country_code(name).map(|code| format!("'{}'", code.to_lowercase()));
        lowered.contains(&name.to_lowercase()) || code.is_some_and(|code| lowered.contains(&code))
    };
    let (there, missing): (Vec<String>, Vec<String>) = names.into_iter().partition(is_there);
    let words = words(language);
    let say = |template: &str, names: &[String]| template.replace("{names}", &names.join(", "));
    let mut sentences = Vec::new();
    if !there.is_empty() {
        sentences.push(say(if there.len() == 1 { &words.already_one } else { &words.already_many }, &there));
    }
    if !missing.is_empty() {
        sentences.push(say(if missing.len() == 1 { &words.cannot_one } else { &words.cannot_many }, &missing));
    }
    Some(sentences.join(" "))
}

fn when_nothing_changed(explanation: &str, change: Option<&str>, document: &str, language: Language) -> String {
    let app_lines: Vec<&str> = explanation
        .lines()
        .filter(|line| {
            line.starts_with("Trust ") || line.starts_with("Questions:") || line.trim_start().starts_with("- ")
        })
        .collect();
    let said = change.and_then(|change| names_sentence(change, document, language));
    let mut lines = vec![said.unwrap_or_else(|| words(language).nothing_changed.trim().to_owned())];
    lines.extend(app_lines.into_iter().map(str::to_owned));
    lines.join("\n")
}

/// The explanation as the person reads it: the empty enumerations out, and for a change whose document is `old`
/// still, no claim of a change (unless the model answered with `No change:`).
pub(super) fn clean(
    explanation: &str,
    old_document: Option<&str>,
    new_document: &str,
    reply: &str,
    change: Option<&str>,
    language: Language,
) -> String {
    let explanation = drop_empty_enumeration(explanation);
    match old_document {
        Some(old) if super::extract::same_document(new_document, old) && !super::intent::is_no_change(reply) => {
            when_nothing_changed(&explanation, change, new_document, language)
        }
        _ => explanation,
    }
}

#[cfg(test)]
mod tests;
