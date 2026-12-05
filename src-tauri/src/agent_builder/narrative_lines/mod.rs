//! What a report's narrative step is told about its entries.
//!
//! A fifth retest asked for a narrative "per country and per segment". The report came back with
//! one general entry for the segments, entries titled with codes (`ID`, `PH`) and a block label
//! (`AuroraRun.id`). A model fills `items` with whatever title is nearest in the facts unless it is
//! told what a title is, and it writes one entry per thing only when its instruction names each
//! thing the person asked for. The request says which things (`per country`, `per segment`), so
//! the app reads them from it and adds one sentence, once, to the step's last user message:
//! an entry for each thing the instruction does not name yet, and a title in words.
//!
//! The sentence is written once and recognised by its words in any later round (also when a model
//! reworded it), so rounds and revisions never stack it. It joins the paragraph of the coverage line
//! of `block_checks` when that is the last one, so a step has one helper paragraph, not two.

use regex::Regex;
use serde_json::{json, Value as Json};

use super::language::Language;
use super::sql_checks::read_paths;

/// A kind of entry a request can name, in both languages.
struct Unit {
    key: &'static str,
    english: &'static str,
    indonesian: &'static str,
    /// Words of the request that name it (singular and plural).
    words: &'static [&'static str],
}

const UNITS: &[Unit] = &[
    Unit { key: "country", english: "country", indonesian: "negara", words: &["country", "countries", "negara"] },
    Unit { key: "segment", english: "segment", indonesian: "segmen", words: &["segment", "segments", "segmen"] },
    Unit { key: "brand", english: "brand", indonesian: "merek", words: &["brand", "brands", "merek"] },
    Unit { key: "storefront", english: "storefront", indonesian: "storefront", words: &["storefront", "storefronts"] },
    Unit { key: "store", english: "store", indonesian: "toko", words: &["store", "stores", "toko"] },
];

const DISTRIBUTIVE: &str = r"(?:per|each|every|by|tiap|setiap|masing-masing)";

impl Unit {
    fn name(&self, language: Language) -> &'static str {
        match language {
            Language::Indonesian => self.indonesian,
            _ => self.english,
        }
    }

    fn pattern(&self) -> String {
        format!(r"\b{DISTRIBUTIVE}\s+(?:{})\b", self.words.join("|"))
    }

    /// Whether `request` asks for something per this kind of entry ("per segment", "tiap negara").
    fn asked_in(&self, request: &str) -> bool {
        Regex::new(&self.pattern()).is_ok_and(|pattern| pattern.is_match(request))
    }

    /// Whether the instruction (lowercase) already names an entry for each of this kind.
    fn named_in(&self, instruction: &str) -> bool {
        let words = self.words.join("|");
        Regex::new(&format!(
            r"\b{DISTRIBUTIVE}\s+(?:\w+\s+)?(?:{words})\b|\bone\s+\w+\s+(?:for|per)\s+(?:each|every)\s+(?:{words})\b"
        ))
        .is_ok_and(|pattern| pattern.is_match(instruction))
    }
}

/// Words of a title instruction, in either language, that a rewording keeps.
const TITLE_MARKERS: &[&str] = &["spelled out", "spell out", "readable name", "nama yang mudah dibaca", "dieja"];

/// The words by which the app's coverage paragraph (`block_checks`) is recognised.
const COVERAGE_MARKERS: &[&str] = &["one entry for each of these names", "satu entri untuk setiap nama ini"];

fn units_asked(request: &str) -> Vec<&'static Unit> {
    let lowered = request.to_lowercase();
    UNITS.iter().filter(|unit| unit.asked_in(&lowered)).collect()
}

/// Whether the step writes `items` with a `title` each: the narrative of a report.
fn writes_titled_items(step: &Json) -> bool {
    step.pointer("/structured_output/schema/properties")
        .and_then(Json::as_object)
        .is_some_and(|properties| properties.values().any(|field| field.pointer("/items/properties/title").is_some()))
}

fn join_names(names: &[&str], language: Language) -> String {
    let and = match language {
        Language::Indonesian => "dan",
        _ => "and",
    };
    match names {
        [] => String::new(),
        [only] => (*only).to_owned(),
        [rest @ .., last] => format!("{} {and} {last}", rest.join(", ")),
    }
}

/// The sentence for `step`, or `None` when its instruction already says all of it.
fn sentence(step: &Json, request: &str, language: Language) -> Option<String> {
    let told = step.get("prompt_template").map(Json::to_string).unwrap_or_default().to_lowercase();
    let asked = units_asked(request);
    let missing: Vec<&Unit> = asked.iter().copied().filter(|unit| !unit.named_in(&told)).collect();
    let covered_already = asked.len() > missing.len();
    let mut parts: Vec<String> = Vec::new();
    if !missing.is_empty() {
        let names: Vec<&str> = missing.iter().map(|unit| unit.name(language)).collect();
        parts.push(match (language, covered_already) {
            (Language::Indonesian, true) => {
                format!("Tulis juga satu entri untuk setiap {}, tidak ada yang terlewat.", join_names(&names, language))
            }
            (Language::Indonesian, false) => {
                format!("Tulis satu entri untuk setiap {}, tidak ada yang terlewat.", join_names(&names, language))
            }
            (_, true) => format!("Also write one entry for each {}, none left out.", join_names(&names, language)),
            (_, false) => format!("Write one entry for each {}, none left out.", join_names(&names, language)),
        });
    }
    if !TITLE_MARKERS.iter().any(|marker| told.contains(marker)) {
        let kinds: Vec<&str> = asked.iter().map(|unit| unit.name(language)).collect();
        parts.push(match language {
            Language::Indonesian => {
                let kind = if kinds.is_empty() { "nama".to_owned() } else { join_names(&kinds, language) };
                format!("Beri tiap entri judul berupa {kind} yang dieja lengkap, bukan kode atau label dari sheet.")
            }
            _ => {
                let kind = if kinds.is_empty() { "name".to_owned() } else { kinds.join(" or ") };
                format!("Give each entry a title in words (the {kind} spelled out), never a code or a label copied from a sheet.")
            }
        });
    }
    (!parts.is_empty()).then(|| parts.join(" "))
}

/// `flow_yaml` with the sentence added to the last user message of each `llm` step that writes
/// titled `items` from the facts of a data step (`duckdb.query`, `excel-csv.*`).
pub(super) fn add_entry_lines(flow_yaml: String, request: &str, language: Language) -> String {
    let Ok(Json::Object(mut document)) = serde_saphyr::from_str::<Json>(&flow_yaml) else { return flow_yaml };
    let Some(nodes) = document.get_mut("graph").and_then(|graph| graph.get_mut("nodes")).and_then(Json::as_array_mut)
    else {
        return flow_yaml;
    };
    let sources: Vec<String> = nodes
        .iter()
        .filter(|node| {
            node.get("type")
                .and_then(Json::as_str)
                .is_some_and(|kind| kind == "duckdb.query" || kind.starts_with("excel-csv."))
        })
        .filter_map(|node| node.get("id").and_then(Json::as_str).map(str::to_owned))
        .collect();
    let mut added = 0;
    for step in nodes.iter_mut().filter(|node| node.get("type").and_then(Json::as_str) == Some("llm")) {
        if !writes_titled_items(step) {
            continue;
        }
        let Some(messages) = step.get("prompt_template").and_then(Json::as_array) else { continue };
        let told = Json::Array(messages.clone());
        if !sources.iter().any(|id| !read_paths(&told, id).is_empty()) {
            continue;
        }
        let Some(line) = sentence(step, request, language) else { continue };
        let Some(messages) = step.get_mut("prompt_template").and_then(Json::as_array_mut) else { continue };
        let last_user =
            messages.iter_mut().rev().find(|message| message.get("role").and_then(Json::as_str) == Some("user"));
        match last_user {
            Some(message) => {
                let text = message.get("text").and_then(Json::as_str).unwrap_or_default().trim_end().to_owned();
                let last_paragraph = text.rsplit("\n\n").next().unwrap_or_default().to_lowercase();
                let joins_coverage = COVERAGE_MARKERS.iter().any(|marker| last_paragraph.contains(marker));
                message["text"] =
                    json!(if joins_coverage { format!("{text} {line}") } else { format!("{text}\n\n{line}") });
            }
            None => messages.push(json!({ "role": "user", "text": line })),
        }
        added += 1;
    }
    if added == 0 {
        return flow_yaml;
    }
    match serde_saphyr::to_string(&Json::Object(document)) {
        Ok(yaml) => {
            log::info!("{added} narrative step(s) now say what their entries and titles are");
            yaml
        }
        Err(error) => {
            log::warn!("could not write the document back after adding the entry lines: {error}");
            flow_yaml
        }
    }
}

#[cfg(test)]
mod tests;
