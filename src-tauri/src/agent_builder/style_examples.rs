//! The style of last month's deck, told to the step that writes this month's texts.
//!
//! A report whose deck already has narrative ("Overall performance: ...", with a closing sentence
//! that says what to do) should read like that deck. The twelfth retest wrote one flat sentence per
//! country with no advice, although the deck it filled showed what a good paragraph looks like. The
//! deck's own paragraphs are the best example of tone, order of ideas and closing sentence, so the
//! app puts up to two of them in the instruction of the narrative step, taken from different slides
//! (never two paragraphs about the same market), told as a style to follow and never as numbers or
//! names to copy. The texts come from the deck the person attached, on this computer; a paragraph
//! that holds an email address or a phone number is never used.
//!
//! The wording of the instruction is a Markdown file ([`TEXT`]), one section per language.

use serde_json::{json, Value as Json};

use super::deck_narrative_map::narrative_items;
use super::deck_places::deck_of;
use super::file_structure::{DeckFacts, ExampleFileInfo};
use super::language::Language;

const FILL: &str = "pptx-template.fill";
/// The wording, `## en` and `## id` sections with `{examples}` where the paragraphs go.
const TEXT: &str = include_str!("style_examples.md");
/// Fewest words of a paragraph that is an example of narrative (a label or a caption is not).
const MIN_WORDS: usize = 28;
/// Most characters of an example: a long paragraph is cut at a sentence.
const MAX_CHARS: usize = 700;
/// Most examples told.
const MAX_EXAMPLES: usize = 2;

/// The first words of the instruction, to tell that the step was told already.
pub(super) const MARK: &str = "STYLE EXAMPLES";

fn looks_personal(text: &str) -> bool {
    text.contains('@') || text.chars().filter(char::is_ascii_digit).count() >= 7 && !text.contains(' ')
}

/// A paragraph of narrative: sentences with figures in them, not a label, a title or a table caption.
pub(super) fn is_narrative(text: &str) -> bool {
    let words = text.split_whitespace().count();
    words >= MIN_WORDS
        && text.chars().any(|character| character.is_ascii_digit())
        && text.matches(['.', '!', '?']).count() >= 2
        && !looks_personal(text)
        && !text.contains("{{")
}

fn cut_at_sentence(text: &str) -> String {
    if text.chars().count() <= MAX_CHARS {
        return text.to_owned();
    }
    let mut kept = String::new();
    for sentence in text.split_inclusive(". ") {
        if !kept.is_empty() && kept.chars().count() + sentence.chars().count() > MAX_CHARS {
            break;
        }
        kept.push_str(sentence);
    }
    kept.trim().to_owned()
}

/// Up to [`MAX_EXAMPLES`] paragraphs of `deck`, each from another slide, the longest first.
pub(super) fn examples_of(deck: &DeckFacts) -> Vec<String> {
    let mut best: Vec<(usize, usize, &String)> = Vec::new();
    for slide in &deck.slides {
        if let Some(text) = slide
            .texts
            .iter()
            .filter(|text| is_narrative(text) && slide.title.as_deref() != Some(text.as_str()))
            .max_by_key(|text| text.split_whitespace().count())
        {
            best.push((text.split_whitespace().count(), slide.number, text));
        }
    }
    // The longest paragraph of a slide is its narrative; two slides of the same kind (a slide per country)
    // say the same things, so the examples are taken from slides far apart in the deck.
    best.sort_by(|a, b| b.0.cmp(&a.0).then(a.1.cmp(&b.1)));
    let mut picked: Vec<(usize, &String)> = Vec::new();
    for (_, number, text) in best {
        if picked.iter().all(|(taken, _)| taken.abs_diff(number) > 1) {
            picked.push((number, text));
        }
        if picked.len() == MAX_EXAMPLES {
            break;
        }
    }
    picked.sort_by_key(|(number, _)| *number);
    picked.into_iter().map(|(_, text)| cut_at_sentence(text)).collect()
}

/// The section of [`TEXT`] for `language`.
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

/// `flow_yaml` with the style examples of the deck in the instruction of the narrative step of each fill
/// step whose deck has narrative; unchanged when it holds them already or the deck has none.
pub(super) fn add_style_examples(flow_yaml: String, files: &[ExampleFileInfo], language: Language) -> String {
    let Ok(Json::Object(mut document)) = serde_saphyr::from_str::<Json>(&flow_yaml) else { return flow_yaml };
    let Some(nodes) = document.get_mut("graph").and_then(|graph| graph.get_mut("nodes")).and_then(Json::as_array_mut)
    else {
        return flow_yaml;
    };
    let mut wanted: Vec<(String, Vec<String>)> = Vec::new();
    for step in nodes.iter().filter(|node| node.get("type").and_then(Json::as_str) == Some(FILL)) {
        let Some(deck) = deck_of(step, nodes, files).and_then(|deck| deck.deck_facts.as_ref()) else { continue };
        let Some((narrative, _)) = narrative_items(step) else { continue };
        let examples = examples_of(deck);
        if !examples.is_empty() {
            wanted.push((narrative, examples));
        }
    }
    let text = wording(language);
    if wanted.is_empty() || text.is_empty() {
        return flow_yaml;
    }
    let mut changed = false;
    for (narrative, examples) in wanted {
        let Some(step) =
            nodes.iter_mut().find(|node| node.get("id").and_then(Json::as_str) == Some(narrative.as_str()))
        else {
            continue;
        };
        let Some(messages) = step.get_mut("prompt_template").and_then(Json::as_array_mut) else { continue };
        if messages.iter().any(|message| message.get("text").and_then(Json::as_str).is_some_and(|t| t.contains(MARK))) {
            continue;
        }
        let listed = examples.iter().map(|example| format!("- {example}")).collect::<Vec<_>>().join("\n");
        let block = format!("{MARK}\n{}", text.replace("{examples}", &listed));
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
