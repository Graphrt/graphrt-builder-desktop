//! A text written for a deck fits the box the deck has for it.
//!
//! The deck fill flags a text that is longer than the box it replaces, after the run. The step that
//! writes the text can be told the size in advance: the deck's own narrative paragraphs say how much a
//! box holds. The longest of them, with a quarter more for the month that has more to say, is the most
//! words a paragraph may have, and the app adds that sentence to the instruction of the narrative step.
//! The wording is a Markdown file ([`TEXT`]) in both languages.

use serde_json::{json, Value as Json};

use super::deck_narrative_map::narrative_items;
use super::deck_places::deck_of;
use super::file_structure::{DeckFacts, ExampleFileInfo};
use super::language::Language;
use super::style_examples::is_narrative;

const FILL: &str = "pptx-template.fill";
const TEXT: &str = include_str!("text_fit.md");
/// The first words of the instruction, to tell that the step was told already.
pub(super) const MARK: &str = "TEXT LENGTH";
/// Round the limit to a multiple of this many words.
const ROUND_TO: usize = 5;

/// The most words a paragraph of the narrative may have for `deck`, `None` when the deck has no narrative.
pub(super) fn word_limit(deck: &DeckFacts) -> Option<usize> {
    let longest = deck
        .slides
        .iter()
        .flat_map(|slide| slide.texts.iter().filter(|text| slide.title.as_deref() != Some(text.as_str())))
        .filter(|text| is_narrative(text))
        .map(|text| text.split_whitespace().count())
        .max()?;
    Some((longest * 5).div_ceil(4).div_ceil(ROUND_TO) * ROUND_TO)
}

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

/// `flow_yaml` with the length of a deck's paragraphs told to the narrative step of each fill step.
pub(super) fn add_word_limit(flow_yaml: String, files: &[ExampleFileInfo], language: Language) -> String {
    let Ok(Json::Object(mut document)) = serde_saphyr::from_str::<Json>(&flow_yaml) else { return flow_yaml };
    let Some(nodes) = document.get_mut("graph").and_then(|graph| graph.get_mut("nodes")).and_then(Json::as_array_mut)
    else {
        return flow_yaml;
    };
    let mut wanted: Vec<(String, usize)> = Vec::new();
    for step in nodes.iter().filter(|node| node.get("type").and_then(Json::as_str) == Some(FILL)) {
        let Some(deck) = deck_of(step, nodes, files).and_then(|deck| deck.deck_facts.as_ref()) else { continue };
        let (Some((narrative, _)), Some(limit)) = (narrative_items(step), word_limit(deck)) else { continue };
        wanted.push((narrative, limit));
    }
    let text = wording(language);
    let mut changed = false;
    for (narrative, limit) in wanted {
        let Some(step) =
            nodes.iter_mut().find(|node| node.get("id").and_then(Json::as_str) == Some(narrative.as_str()))
        else {
            continue;
        };
        let Some(messages) = step.get_mut("prompt_template").and_then(Json::as_array_mut) else { continue };
        if text.is_empty()
            || messages
                .iter()
                .any(|message| message.get("text").and_then(Json::as_str).is_some_and(|t| t.contains(MARK)))
        {
            continue;
        }
        let block = format!("{MARK}\n{}", text.replace("{words}", &limit.to_string()));
        match messages.iter_mut().find(|message| message.get("role").and_then(Json::as_str) == Some("system")) {
            Some(message) => {
                let current = message.get("text").and_then(Json::as_str).unwrap_or_default().trim_end().to_owned();
                message["text"] = json!(format!("{current}\n\n{block}"));
            }
            None => messages.insert(0, json!({ "role": "system", "text": block })),
        }
        changed = true;
    }
    if !changed {
        return flow_yaml;
    }
    serde_saphyr::to_string(&Json::Object(document)).unwrap_or(flow_yaml)
}

#[cfg(test)]
mod tests;
