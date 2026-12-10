//! What a report text must not say, and how long its sentence under a table may be.
//!
//! Round 29's p2 filled the slide of Indonesia with "CRM sales were not provided in USD in the facts list": the model
//! told the reader about its own input, and the sentence went into the deck. The same step wrote a sentence of 226
//! characters for a box that held 82, and no entry at all for two of five markets. The rules are the same for every
//! report: the wording and the phrases are in `report_text_rules.md` (both languages) and every model step that writes
//! the text of a report gets them, as a sentence of its instruction and as `revise.checks.forbid` entries, so a text that
//! breaks one is asked again instead of reaching the deck.

use serde_json::{json, Value as Json};

use super::deck_narrative_map::{family_of, narrative_items, table_sentence};
use super::deck_places::deck_of;
use super::file_structure::ExampleFileInfo;
use super::language::Language;
use super::number_format::{timeout_for, CALL_MS};
use super::style_checks::writes_report_text;

const TEXT: &str = include_str!("report_text_rules.md");
const FILL: &str = "pptx-template.fill";
/// The first words of the paragraphs, to tell that the step was told already.
pub(super) const ENTRIES_MARK: &str = "ENTRIES";
const STATUS_MARK: &str = "STATUS LENGTH";
const EMPTY_MARK: &str = "EMPTY FIGURES";
/// An amount of money written as zero (`USD 0`, `Rp 0`, `$0.00`, `IDR 0`), as a whole word and not part of a longer number.
const ZERO_MONEY: &str =
    r"(?i)(?:^|[^\d.,])(?:USD|IDR|SGD|MYR|PHP|VND|THB|Rp|\$)\s?0(?:[.,]0+)?(?:[^\d.,]|[.,](?:[^\d]|$)|$)";

/// A section of the file (`entries en`, `status id`, `phrases`) as one text.
fn section(name: &str) -> String {
    let wanted = format!("## {name}");
    let mut found = false;
    let mut lines: Vec<&str> = Vec::new();
    for line in TEXT.lines() {
        if line.starts_with("## ") {
            found = line.trim() == wanted;
        } else if found {
            lines.push(line);
        }
    }
    lines.join("\n").trim().to_owned()
}

fn lang(language: Language) -> &'static str {
    if language == Language::Indonesian {
        "id"
    } else {
        "en"
    }
}

/// The phrases the text must not use.
pub(super) fn phrases() -> Vec<String> {
    section("phrases").lines().map(str::trim).filter(|line| !line.is_empty()).map(str::to_owned).collect()
}

/// How long the sentence under the table of a market's slide may be: its template sentence with a quarter more.
fn status_limit(sentence: &str) -> (usize, usize) {
    let words = (sentence.split_whitespace().count() * 5).div_ceil(4);
    let chars = (sentence.chars().count() * 5).div_ceil(4).div_ceil(5) * 5;
    (words, chars)
}

/// `flow_yaml` with the rules of a report text on each model step that writes one; `status` is limited on the narrative
/// of a deck with a sentence under the table of each market.
pub(super) fn add_report_text_rules(flow_yaml: String, files: &[ExampleFileInfo], language: Language) -> String {
    let Ok(Json::Object(mut document)) = serde_saphyr::from_str::<Json>(&flow_yaml) else { return flow_yaml };
    let Some(nodes) = document.get_mut("graph").and_then(|graph| graph.get_mut("nodes")).and_then(Json::as_array_mut)
    else {
        return flow_yaml;
    };
    // The sentence limit of each narrative (the step, the key of its list of entries, words, characters).
    let mut sentences: Vec<(String, String, usize, usize)> = Vec::new();
    for step in nodes.iter().filter(|node| node.get("type").and_then(Json::as_str) == Some(FILL)) {
        let Some(deck) = deck_of(step, nodes, files).and_then(|deck| deck.deck_facts.as_ref()) else { continue };
        let (Some((narrative, items)), Some(family)) = (narrative_items(step), family_of(deck)) else { continue };
        let Some(sentence) = table_sentence(deck, &family) else { continue };
        let (words, chars) = status_limit(sentence);
        sentences.push((narrative, items, words, chars));
    }
    let entries = section(&format!("entries {}", lang(language)));
    let status = section(&format!("status {}", lang(language)));
    let empty = section(&format!("empty {}", lang(language)));
    let mut changed = false;
    for step in nodes
        .iter_mut()
        .filter(|node| node.get("type").and_then(Json::as_str) == Some("llm"))
        .filter(|node| writes_report_text(node))
    {
        let id = step.get("id").and_then(Json::as_str).unwrap_or_default().to_owned();
        let limit = sentences.iter().find(|(narrative, ..)| *narrative == id).cloned();
        let mut blocks: Vec<(String, String)> = vec![(EMPTY_MARK.to_owned(), empty.clone())];
        if step.pointer("/grounding/attribution/entities").is_some() {
            blocks.push((ENTRIES_MARK.to_owned(), entries.clone()));
        }
        if let Some((_, _, words, chars)) = &limit {
            blocks.push((
                STATUS_MARK.to_owned(),
                status.replace("{words}", &words.to_string()).replace("{chars}", &chars.to_string()),
            ));
        }
        for (mark, text) in blocks {
            changed |= tell(step, &mark, &text);
        }
        changed |= check(step, limit.as_ref(), language);
    }
    if !changed {
        return flow_yaml;
    }
    serde_saphyr::to_string(&Json::Object(document)).unwrap_or(flow_yaml)
}

/// The paragraph (its first line is `mark`, unless the text already starts with it) in the system message of `step`.
fn tell(step: &mut Json, mark: &str, text: &str) -> bool {
    let Some(messages) = step.get_mut("prompt_template").and_then(Json::as_array_mut) else { return false };
    let first_word = text.lines().next().unwrap_or_default().trim();
    // A paragraph of the file that opens with a line in capitals carries its own marker.
    let own = first_word.chars().any(char::is_alphabetic) && first_word == first_word.to_uppercase();
    let marker = if own { first_word } else { mark };
    if text.is_empty()
        || messages.iter().any(|message| message.get("text").and_then(Json::as_str).is_some_and(|t| t.contains(marker)))
    {
        return false;
    }
    let block = if text.starts_with(marker) { text.to_owned() } else { format!("{marker}\n{text}") };
    match messages.iter_mut().find(|message| message.get("role").and_then(Json::as_str) == Some("system")) {
        Some(message) => {
            let current = message.get("text").and_then(Json::as_str).unwrap_or_default().trim_end().to_owned();
            message["text"] = json!(format!("{current}\n\n{block}"));
        }
        None => messages.insert(0, json!({ "role": "system", "text": block })),
    }
    true
}

/// The `forbid` entries: the phrases, and the length of `status` when the deck's box is known.
fn check(step: &mut Json, limit: Option<&(String, String, usize, usize)>, language: Language) -> bool {
    let Some(fields) = step.as_object_mut() else { return false };
    let (added, rounds) = {
        let revise = fields.entry("revise").or_insert_with(|| json!({}));
        let Some(revise) = revise.as_object_mut() else { return false };
        let checks = revise.entry("checks").or_insert_with(|| json!({}));
        let Some(checks) = checks.as_object_mut() else { return false };
        let forbid = checks.entry("forbid").or_insert_with(|| json!([]));
        let Some(forbid) = forbid.as_array_mut() else { return false };
        let mut added = false;
        if !forbid.iter().any(|entry| entry.get("name").and_then(Json::as_str) == Some("meta_text")) {
            let message = if language == Language::Indonesian {
                "Jangan menyebut fakta, daftar fakta, atau apa yang tidak diberikan: tulis angkanya atau hilangkan kalimatnya."
            } else {
                "Do not mention the facts, a list of facts or what was not provided: write the figure, or leave the sentence out."
            };
            for phrase in phrases() {
                forbid.push(json!({ "name": "meta_text", "text": phrase, "message": message }));
            }
            added = true;
        }
        if !forbid.iter().any(|entry| entry.get("name").and_then(Json::as_str) == Some("zero_money")) {
            let message = if language == Language::Indonesian {
                "Penjualan 0 berarti angkanya kosong di fakta (misalnya kurs belum diisi): hilangkan penjualannya dari kalimat, jangan menulis USD 0."
            } else {
                "A sales figure of 0 means the figure is empty in the facts (for example the rate is not filled in): leave the sales out of the sentence, do not write USD 0."
            };
            forbid.push(json!({ "name": "zero_money", "pattern": ZERO_MONEY, "message": message }));
            added = true;
        }
        if let Some((_, items, words, chars)) = limit {
            if !forbid.iter().any(|entry| entry.get("name").and_then(Json::as_str) == Some("status_length")) {
                let message = if language == Language::Indonesian {
                    format!("Pendekkan `status` menjadi satu kalimat paling banyak {words} kata: kotak di dek hanya muat sekitar {chars} karakter.")
                } else {
                    format!("Shorten `status` to one sentence of at most {words} words: the box of the deck holds about {chars} characters.")
                };
                forbid.push(json!({
                    "name": "status_length",
                    "pattern": format!("(?s)^.{{{},}}$", chars + 1),
                    "fields": [format!("{items}[*].status")],
                    "message": message,
                }));
                added = true;
            }
        }
        if added {
            revise.entry("max_rounds").or_insert_with(|| json!(2));
        }
        (added, revise.get("max_rounds").and_then(Json::as_u64).unwrap_or(1))
    };
    if added && fields.get("timeout_ms").is_none() {
        fields.insert("timeout_ms".to_owned(), json!(timeout_for(rounds, CALL_MS)));
    }
    added
}

#[cfg(test)]
mod tests;
