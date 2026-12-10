//! The figures of a report text are written as a person reads them, not as the data stores them.
//!
//! Round 27's p2 filled the boxes of the deck with "CRM customer share 0.1773 and CRM sales share 0.1705", "GMV local
//! 4225942346.2" and "down 0.1515": the numbers were all in the facts, so the number check passed them, and the tables
//! of the same slide said 17.73%, 2,600 and USD 45,043. The cells of a table take the format of the template cell, but
//! a sentence a model writes takes the format of what it read. Two things are added to each model step that writes the
//! text of a report, whatever the deck or the report: a paragraph in the instruction that says how figures are written
//! (the wording is [`TEXT`], in both languages, so it can be edited without code) and a `revise.checks.forbid` entry for
//! each shape of a raw number (a ratio written as a decimal, a long number with no thousand separator), so a text that
//! has one is asked again instead of reaching the deck.

use serde_json::{json, Value as Json};

use super::language::Language;
use super::style_checks::writes_report_text;

const TEXT: &str = include_str!("number_format.md");
/// The first words of the paragraph, to tell that the step was told already.
pub(super) const MARK: &str = "NUMBER FORMAT";

/// What one call of a model may take, in milliseconds: the engine's own limit for a node. A step that is asked again
/// for a revision makes a call for each round, so its limit is this for each of them (round 29: p1's narrative was asked
/// again for the figures it wrote raw, three calls of 40 to 60 seconds did not fit the 120 seconds of one, and the run
/// stopped at the step before the deck).
pub(super) const CALL_MS: u64 = 120_000;

/// The time a step that may be revised `rounds` times is given: a call for the answer and one for each revision.
pub(super) fn timeout_for(rounds: u64, call_ms: u64) -> u64 {
    (rounds + 1) * call_ms
}

/// A shape of a raw number and what to tell the model to do with it.
struct Raw {
    name: &'static str,
    pattern: &'static str,
    english: &'static str,
    indonesian: &'static str,
}

const RAW: &[Raw] = &[
    Raw {
        name: "raw_ratio",
        // 0.1773 or 0.19 as a word of its own, not 0.19% and not 10.19.
        pattern: r"(?:^|[\s(])0[.,]\d{2,}(?:[\s),;:]|[.,](?:\s|$)|$)",
        english: "Write a ratio as a percentage with the decimals of the report tables (0.1773 is 17.73%), never as a decimal.",
        indonesian: "Tulis rasio sebagai persen dengan desimal seperti tabel laporan (0,1773 menjadi 17,73%), bukan desimal.",
    },
    Raw {
        name: "raw_number",
        // 45043.47, 4225942346 or 2600: five digits or more, or four that are no year (1900 to 2099), with no separator.
        pattern: r"(?:^|[\s(])(?:\d{5,}|(?:1[0-8]|2[1-9]|[3-9]\d)\d{2})(?:[.,]\d+)?(?:[\s),;:%]|[.,](?:\s|$)|$)",
        english: "Write a number of five digits or more with the thousand separator and an amount with its currency code (2,600 and USD 45,043), never 2600 or 45043.47.",
        indonesian: "Tulis angka lima digit atau lebih dengan pemisah ribuan dan nilai uang dengan kode mata uangnya (2.600 dan USD 45.043), bukan 2600 atau 45043,47.",
    },
];

fn wording(language: Language) -> String {
    let wanted = if language == Language::Indonesian { "## id" } else { "## en" };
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

/// `flow_yaml` with each model step that writes the text of a report told how figures are written and checked for the
/// shapes of a raw number. A step that has the paragraph or an entry of the same name is left as it is.
pub(super) fn add_number_format(flow_yaml: String, language: Language) -> String {
    let Ok(Json::Object(mut document)) = serde_saphyr::from_str::<Json>(&flow_yaml) else { return flow_yaml };
    let Some(nodes) = document.get_mut("graph").and_then(|graph| graph.get_mut("nodes")).and_then(Json::as_array_mut)
    else {
        return flow_yaml;
    };
    let text = wording(language);
    let mut changed = false;
    for step in nodes
        .iter_mut()
        .filter(|node| node.get("type").and_then(Json::as_str) == Some("llm"))
        .filter(|node| writes_report_text(node))
    {
        changed |= tell(step, &text);
        changed |= check(step, language);
    }
    if !changed {
        return flow_yaml;
    }
    serde_saphyr::to_string(&Json::Object(document)).unwrap_or(flow_yaml)
}

/// The paragraph in the system message of `step` (one is added when it has none). Whether it changed.
fn tell(step: &mut Json, text: &str) -> bool {
    let Some(messages) = step.get_mut("prompt_template").and_then(Json::as_array_mut) else { return false };
    if text.is_empty()
        || messages.iter().any(|message| message.get("text").and_then(Json::as_str).is_some_and(|t| t.contains(MARK)))
    {
        return false;
    }
    let block = format!("{MARK}\n{text}");
    match messages.iter_mut().find(|message| message.get("role").and_then(Json::as_str) == Some("system")) {
        Some(message) => {
            let current = message.get("text").and_then(Json::as_str).unwrap_or_default().trim_end().to_owned();
            message["text"] = json!(format!("{current}\n\n{block}"));
        }
        None => messages.insert(0, json!({ "role": "system", "text": block })),
    }
    true
}

/// The `forbid` entries for the shapes of a raw number on `step`, and the time the revisions need. Whether it changed.
fn check(step: &mut Json, language: Language) -> bool {
    let Some(fields) = step.as_object_mut() else { return false };
    let (added, rounds) = {
        let revise = fields.entry("revise").or_insert_with(|| json!({}));
        let Some(revise) = revise.as_object_mut() else { return false };
        let checks = revise.entry("checks").or_insert_with(|| json!({}));
        let Some(checks) = checks.as_object_mut() else { return false };
        let forbid = checks.entry("forbid").or_insert_with(|| json!([]));
        let Some(forbid) = forbid.as_array_mut() else { return false };
        let mut added = false;
        for raw in RAW {
            if forbid.iter().any(|entry| entry.get("name").and_then(Json::as_str) == Some(raw.name)) {
                continue;
            }
            let message = if language == Language::Indonesian { raw.indonesian } else { raw.english };
            forbid.push(json!({ "name": raw.name, "pattern": raw.pattern, "message": message }));
            added = true;
        }
        if added {
            revise.entry("max_rounds").or_insert_with(|| json!(2));
        }
        (added, revise.get("max_rounds").and_then(Json::as_u64).unwrap_or(1))
    };
    // A step that is asked again makes a call for each round: the limit of one call is not enough for all of them. An
    // agent built before this was given has the checks and no limit (round 29's p1): it gets the limit at its next change.
    if fields.get("timeout_ms").is_none() {
        fields.insert("timeout_ms".to_owned(), json!(timeout_for(rounds, CALL_MS)));
        return true;
    }
    added
}

#[cfg(test)]
mod tests;
