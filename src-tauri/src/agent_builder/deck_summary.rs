//! The summary slide of a deck that repeats a slide per market: one line for each market and a closing sentence.
//!
//! Round 30's deck kept slide 18 ("Summary": `Aurora Run ID: 486 converted customers, USD 53,088 CRM sales.` for each
//! market, and a sentence of advice) as last month's, although the person answered the question about it. The model saw the
//! slide only after round 29's note change and wrote no rule for it: a slide with no named box and lines that only the
//! deck's own words describe is not one a model guesses a rule for. The app finds such a slide (two or more lines that each
//! name a market of the family with its code and a colon), asks the narrative for the lines and the closing sentence, and
//! writes the rule of the map that fills them, whatever the deck's words are. The wording for the model is
//! `deck_summary.md` (both languages).

use regex::Regex;
use serde_json::{json, Value as Json};

use super::deck_narrative_map::{family_of, narrative_items, Family};
use super::deck_places::deck_of;
use super::file_structure::{DeckFacts, ExampleFileInfo, SlideFacts};
use super::language::Language;

const FILL: &str = "pptx-template.fill";
const TEXT: &str = include_str!("deck_summary.md");
/// The marker line of the paragraph of the instruction.
pub(super) const MARK: &str = "SUMMARY SLIDE";
const MARK_ID: &str = "SLIDE RINGKASAN";
/// The names of the narrative's fields.
pub(super) const LINES: &str = "summary_lines";
pub(super) const CLOSING: &str = "closing_advice";
/// The names of the values of the fill step the app's rule reads.
const LINES_VALUE: &str = "deck_summary_lines";
const CLOSING_VALUE: &str = "deck_closing_advice";
/// The name of the app's rule of the map.
const RULE: &str = "summary of the month";

/// The summary slide of a deck: the lines for the markets, the line that starts the first one, and the closing sentence.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct SummarySlide {
    pub number: usize,
    /// The lines for the markets, as last month's deck has them, in order.
    pub lines: Vec<String>,
    /// What the first line starts with (up to and including the code and its colon).
    pub start: String,
    /// What every line starts with before its code (`Aurora Run `).
    pub market_prefix: String,
    /// The sentence of advice, when the slide has one.
    pub closing: Option<String>,
}

/// The slide of `deck` that is not one of the family and has a line for each of two or more codes of it.
pub(super) fn summary_slide(deck: &DeckFacts, family: &Family) -> Option<SummarySlide> {
    let code_pattern = family.codes.iter().map(|code| regex::escape(code)).collect::<Vec<_>>().join("|");
    let line = Regex::new(&format!(r"^(.*?\b(?:{code_pattern}):)")).ok()?;
    deck.slides.iter().find_map(|slide| {
        // A slide of the family names its market in its title.
        if slide
            .title
            .as_deref()
            .is_some_and(|title| family.codes.iter().any(|code| title.contains(&format!(" {code}"))))
        {
            return None;
        }
        let lines: Vec<&String> = slide.texts.iter().filter(|text| line.is_match(text)).collect();
        let distinct: std::collections::BTreeSet<&str> = lines
            .iter()
            .filter_map(|text| family.codes.iter().find(|code| text.contains(&format!("{code}:"))).map(String::as_str))
            .collect();
        if lines.len() < 2 || distinct.len() < 2 {
            return None;
        }
        let first = lines.first()?;
        let start = line.captures(first)?.get(1)?.as_str().to_owned();
        let closing = slide
            .texts
            .iter()
            .rev()
            .find(|text| !lines.contains(text) && !text.starts_with('\u{a9}') && text.split_whitespace().count() >= 6)
            .cloned();
        let code = family.codes.iter().find(|code| start.ends_with(&format!("{code}:")))?;
        let market_prefix = start.strip_suffix(&format!("{code}:"))?.to_owned();
        let lines = lines.into_iter().cloned().collect();
        Some(SummarySlide { number: slide.number, lines, start, market_prefix, closing })
    })
}

fn wording(language: Language) -> String {
    let wanted = if language == Language::Indonesian { "## lines id" } else { "## lines en" };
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

/// `flow_yaml` with, for each fill step over a deck with a summary slide: the narrative asked for `summary_lines` and
/// `closing_advice`, the step given them as values, and the rule of the map that writes them on the slide.
pub(super) fn add_summary_rules(flow_yaml: String, files: &[ExampleFileInfo], language: Language) -> String {
    let Ok(Json::Object(mut document)) = serde_saphyr::from_str::<Json>(&flow_yaml) else { return flow_yaml };
    let Some(nodes) = document.get_mut("graph").and_then(|graph| graph.get_mut("nodes")).and_then(Json::as_array_mut)
    else {
        return flow_yaml;
    };
    let mut plans: Vec<(String, String, SummarySlide)> = Vec::new();
    for step in nodes.iter().filter(|node| node.get("type").and_then(Json::as_str) == Some(FILL)) {
        // A map that is not an object (a path, a text) is not ours to extend.
        if !step.get("map").is_some_and(Json::is_object) {
            continue;
        }
        let Some(id) = step.get("id").and_then(Json::as_str) else { continue };
        let Some(deck) = deck_of(step, nodes, files).and_then(|deck| deck.deck_facts.as_ref()) else { continue };
        let (Some((narrative, _)), Some(family)) = (narrative_items(step), family_of(deck)) else { continue };
        let Some(slide) = summary_slide(deck, &family) else { continue };
        plans.push((id.to_owned(), narrative, slide));
    }
    let mut changed = false;
    for (fill, narrative, slide) in plans {
        if let Some(step) =
            nodes.iter_mut().find(|node| node.get("id").and_then(Json::as_str) == Some(narrative.as_str()))
        {
            changed |= ask_narrative(step, &slide, language);
        }
        let Some(step) = nodes.iter_mut().find(|node| node.get("id").and_then(Json::as_str) == Some(fill.as_str()))
        else {
            continue;
        };
        let before = step.clone();
        let reference = |field: &str| format!("{{{{#{narrative}.structured_output.{field}#}}}}");
        // The app's values have names of their own: round 31's model gave the step a value called `summary_lines` that
        // held the list of countries, and the slide came out as that list written as JSON.
        if let Some(values) = step.get_mut("values").and_then(Json::as_object_mut) {
            values.insert(LINES_VALUE.to_owned(), json!(reference(LINES)));
            values.insert(CLOSING_VALUE.to_owned(), json!(reference(CLOSING)));
        }
        let mut shapes = vec![
            json!({ "find": { "starts_with": slide.start }, "text": format!("{{{{{LINES_VALUE}}}}}"), "required": false }),
        ];
        let mut written = vec![slide.market_prefix.clone()];
        if let Some(closing) = &slide.closing {
            let words: Vec<&str> = closing.split_whitespace().take(3).collect();
            let start = words.join(" ");
            shapes.push(json!({ "find": { "starts_with": start }, "text": format!("{{{{{CLOSING_VALUE}}}}}"), "required": false }));
            written.push(start);
        }
        let rule = json!({
            "name": RULE,
            "match": { "contains": slide.start },
            "required": false,
            "shapes": shapes,
        });
        if let Some(slides) = step.pointer_mut("/map/slides").and_then(Json::as_array_mut) {
            // The model's own rules for those lines go: two rules for one box write over each other.
            without_rules_for(slides, &written, slide.number);
            slides.retain(|existing| existing.get("name").and_then(Json::as_str) != Some(RULE));
            slides.push(rule);
        }
        changed |= *step != before;
    }
    if !changed {
        return flow_yaml;
    }
    serde_saphyr::to_string(&Json::Object(document)).unwrap_or(flow_yaml)
}

/// The texts of `slide` the app's rule of the summary writes besides the one its `find` names: the plugin replaces the
/// whole box, whose paragraphs are the lines of the markets (the box is found by the first line). Empty for another rule.
pub(super) fn lines_of_the_box(rule: &Json, slide: &SlideFacts) -> Vec<usize> {
    if rule.get("name").and_then(Json::as_str) != Some(RULE) {
        return Vec::new();
    }
    let Some(start) = rule.pointer("/shapes/0/find/starts_with").and_then(Json::as_str) else { return Vec::new() };
    // `Aurora Run ID:` is the first line; the others start with what comes before the code.
    let Some((prefix, _)) = start.trim_end_matches(':').rsplit_once(' ') else { return Vec::new() };
    let prefix = format!("{prefix} ");
    slide
        .texts
        .iter()
        .enumerate()
        .filter(|(_, text)| text.starts_with(&prefix) && text.contains(':'))
        .map(|(index, _)| index)
        .collect()
}

/// `slides` without the shapes of other rules that write a box starting with one of `written` (the lines of the markets,
/// the closing sentence) on the summary slide, and without a rule left with nothing to write.
fn without_rules_for(slides: &mut Vec<Json>, written: &[String], number: usize) {
    slides.retain_mut(|slide| {
        if slide.get("name").and_then(Json::as_str) == Some(RULE) {
            return true;
        }
        // A rule of another slide (by number) is not this one.
        if slide.pointer("/match/index").and_then(Json::as_u64).is_some_and(|index| index != number as u64) {
            return true;
        }
        let Some(shapes) = slide.get_mut("shapes").and_then(Json::as_array_mut) else { return true };
        let had = !shapes.is_empty();
        shapes.retain(|shape| {
            let Some(start) = shape.pointer("/find/starts_with").and_then(Json::as_str) else { return true };
            !written.iter().any(|text| start.starts_with(text.as_str()))
        });
        !had || !shapes.is_empty()
            || slide.get("tables").and_then(Json::as_array).is_some_and(|tables| !tables.is_empty())
    });
}

/// The two fields in the schema of the narrative and the paragraph in its instruction. Whether it changed.
fn ask_narrative(step: &mut Json, slide: &SummarySlide, language: Language) -> bool {
    let mut changed = false;
    if let Some(schema) = step.pointer_mut("/structured_output/schema") {
        if let Some(properties) = schema.get_mut("properties").and_then(Json::as_object_mut) {
            for field in [LINES, CLOSING] {
                if !properties.contains_key(field) {
                    properties.insert(field.to_owned(), json!({ "type": "string" }));
                    changed = true;
                }
            }
        }
        if let Some(required) = schema.get_mut("required").and_then(Json::as_array_mut) {
            for field in [LINES, CLOSING] {
                if !required.iter().any(|name| name == field) {
                    required.push(json!(field));
                }
            }
        }
    }
    let Some(messages) = step.get_mut("prompt_template").and_then(Json::as_array_mut) else { return changed };
    let example =
        slide.lines.iter().take(2).map(|line| format!("`{}`", without_figures(line))).collect::<Vec<_>>().join(" and ");
    // A paragraph an earlier build wrote showed last month's lines with their figures, and round 33's narrative copied
    // them onto the slide. It gets the lines without them.
    let shown_before = slide.lines.iter().take(2).map(|line| format!("`{line}`")).collect::<Vec<_>>().join(" and ");
    for message in messages.iter_mut() {
        let Some(text) = message.get("text").and_then(Json::as_str) else { continue };
        if (text.contains(MARK) || text.contains(MARK_ID)) && text.contains(&shown_before) && shown_before != example {
            let wording = wording(language);
            let note = wording.split("{example}").nth(1).and_then(|rest| rest.split(". ").next()).unwrap_or_default();
            let mended = text.replace(&shown_before, &format!("{example}{note}"));
            message["text"] = json!(mended);
            changed = true;
        }
    }
    if messages.iter().any(|message| {
        message.get("text").and_then(Json::as_str).is_some_and(|text| text.contains(MARK) || text.contains(MARK_ID))
    }) {
        return changed;
    }
    let closing = slide.closing.as_deref().map(|text| format!("`{text}`")).unwrap_or_default();
    let paragraph = wording(language).replace("{example}", &example).replace("{closing}", &closing);
    let target = messages.iter_mut().rev().find(|message| message.get("role").and_then(Json::as_str) == Some("user"));
    match target {
        Some(message) => {
            let current = message.get("text").and_then(Json::as_str).unwrap_or_default().trim_end().to_owned();
            message["text"] = json!(format!("{current}\n\n{paragraph}"));
        }
        None => messages.push(json!({ "role": "user", "text": paragraph })),
    }
    true
}

/// `line` with each figure as `N`: the example shows the words and the order of a line, not last month's figures, which a
/// model copies (round 33's Summary slide kept September's figures although the facts had October's).
fn without_figures(line: &str) -> String {
    static FIGURE: std::sync::OnceLock<Option<Regex>> = std::sync::OnceLock::new();
    match FIGURE.get_or_init(|| Regex::new(r"\d(?:[\d.,]*\d)?").ok()) {
        Some(figure) => figure.replace_all(line, "N").into_owned(),
        None => line.to_owned(),
    }
}

#[cfg(test)]
mod tests;
