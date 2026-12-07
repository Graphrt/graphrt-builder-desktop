//! The part of a deck's template map the app can write: the narrative of each country.
//!
//! A deck with no `{{marks}}` is filled through a template map. A small model (gpt-5.4-mini in the
//! seventh retest) did not write one even with the deck's structure in front of it, and the build
//! could only ask the person which number goes where. The deck says more than that: the slides of
//! one kind repeat per country and differ only by a code in the title (`Aurora Run ID`, `Aurora Run PH`),
//! and each has a labelled paragraph for the overall performance. The narrative step already writes
//! one entry per country, so the app writes the rule that puts each entry's text under that label on
//! the slide of its country, tells the narrative step to give each entry the deck's code for it, and
//! asks only about what it cannot decide: which number goes into each table.

use regex::Regex;
use serde_json::{json, Value as Json};

use super::deck_places::deck_of;
use super::file_structure::{DeckFacts, ExampleFileInfo};
use super::language::Language;

const FILL: &str = "pptx-template.fill";

/// Words of a paragraph label that make it the overall one.
const OVERALL_WORDS: &[&str] = &["overall", "summary", "ringkasan", "keseluruhan", "highlight"];

/// Words by which the sentence about the code is recognised in a prompt, in either language.
const CODE_MARKERS: &[&str] = &["the deck's code", "kode dek"];

/// Slides of one kind: their title with a code replaced by `{{code}}`, and the codes found.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct Family {
    pub title: String,
    pub codes: Vec<String>,
    pub label: String,
}

fn is_overall(label: &str) -> bool {
    let lowered = label.to_lowercase();
    label.trim_end().ends_with(':')
        && label.chars().count() <= 40
        && OVERALL_WORDS.iter().any(|word| lowered.contains(word))
}

/// The slides that repeat per code and have the overall paragraph: the most codes win; a tie goes to
/// the code that comes first in the title. `None` when no kind of slide repeats.
pub(super) fn family_of(deck: &DeckFacts) -> Option<Family> {
    let token = Regex::new(r"\b[A-Z]{2,3}\b").ok()?;
    let mut families: Vec<(usize, String, String, Vec<String>)> = Vec::new();
    for slide in &deck.slides {
        let Some(title) = slide.title.as_deref() else { continue };
        let Some(label) = slide.texts.iter().find(|text| is_overall(text)) else { continue };
        for (index, found) in token.find_iter(title).enumerate() {
            let pattern = format!("{}{{{{code}}}}{}", &title[..found.start()], &title[found.end()..]);
            let code = found.as_str().to_owned();
            match families.iter_mut().find(|(at, known, _, _)| *at == index && *known == pattern) {
                Some((_, _, _, codes)) => {
                    if !codes.contains(&code) {
                        codes.push(code);
                    }
                }
                None => families.push((index, pattern, label.trim().to_owned(), vec![code])),
            }
        }
    }
    families
        .into_iter()
        .filter(|(_, _, _, codes)| codes.len() >= 2)
        .max_by_key(|(index, _, _, codes)| (codes.len(), std::cmp::Reverse(*index)))
        .map(|(_, title, label, codes)| Family { title, codes, label })
}

/// The map of a fill step: one rule that goes through the items of the narrative and puts the text of
/// each under the overall paragraph of the slide that has its code. A slide that no item names is
/// left as it is, and an item whose code no slide has is not an error (`required: false`).
pub(super) fn map_of(family: &Family, items: &str) -> Json {
    json!({
        "version": 1,
        "slides": [{
            "name": "overall performance of each country",
            "for_each": items,
            "label": "{{title}}",
            "match": { "title": family.title, "contains": family.label },
            "required": false,
            "shapes": [{
                "find": { "contains": family.label },
                "paragraphs": [{ "section": family.label, "text": "{{status}}" }]
            }]
        }]
    })
}

fn code_sentence(codes: &[String], language: Language) -> String {
    let list = codes.join(", ");
    match language {
        Language::Indonesian => {
            format!(
                "Beri tiap entri `code`: kode dek untuk entri itu ({list}). Hanya entri satu negara utuh yang memakai kode, persis seperti tertulis di sini; entri segmen, total, atau merek yang tidak punya slide di dek diberi `code` kosong."
            )
        }
        _ => format!(
            "Give each entry a `code`: the deck's code for it ({list}). Only the entry of a whole country gets one, exactly as written here; an entry about a segment, a total or a brand the deck has no slide for gets an empty `code`."
        ),
    }
}

/// The reference the fill step gives to the items of the narrative: `{{#write.structured_output.items#}}`
/// gives (`write`, the name of the `values` key).
pub(super) fn narrative_items(step: &Json) -> Option<(String, String)> {
    let values = step.get("values")?.as_object()?;
    values.iter().find_map(|(key, value)| {
        let reference = value.as_str()?.trim().strip_prefix("{{#")?.strip_suffix("#}}")?;
        let (narrative, field) = reference.split_once('.')?;
        (field == "structured_output.items").then(|| (narrative.to_owned(), key.clone()))
    })
}

/// Whether a slide rule is the one that puts the narrative of each country under the overall paragraph:
/// it goes through the same items and finds the slides by the same title. A model that rewrote the rule in
/// its own words (another name, no `required`) wrote the same rule, and the app's replaces it.
pub(super) fn rule_is_the_narrative_rule(rule: Option<&Json>, family: &Family, items: &str) -> bool {
    rule.is_some_and(|rule| {
        rule.get("for_each").and_then(Json::as_str) == Some(items)
            && rule.pointer("/match/title").and_then(Json::as_str) == Some(family.title.as_str())
    })
}

/// Gives the narrative step the `code` of each entry: a field of its items and a sentence.
fn tell_narrative(nodes: &mut [Json], narrative: &str, family: &Family, language: Language) -> bool {
    let Some(step) = nodes.iter_mut().find(|node| node.get("id").and_then(Json::as_str) == Some(narrative)) else {
        return false;
    };
    let Some(item) =
        step.pointer_mut("/structured_output/schema/properties").and_then(Json::as_object_mut).and_then(|properties| {
            properties.values_mut().find(|field| field.pointer("/items/properties/title").is_some())
        })
    else {
        return false;
    };
    if let Some(properties) = item.pointer_mut("/items/properties").and_then(Json::as_object_mut) {
        properties.entry("code").or_insert_with(|| json!({ "type": "string" }));
    }
    if let Some(required) = item.pointer_mut("/items/required").and_then(Json::as_array_mut) {
        if !required.iter().any(|name| name == "code") {
            required.push(json!("code"));
        }
    }
    let told = step.get("prompt_template").map(Json::to_string).unwrap_or_default().to_lowercase();
    // A model that rewrites the prompt in a revision keeps the idea and drops the list of codes: told
    // only when the codes themselves are in the prompt.
    let listed = told.contains(&family.codes.join(", ").to_lowercase());
    if !listed || !CODE_MARKERS.iter().any(|marker| told.contains(marker)) {
        let line = code_sentence(&family.codes, language);
        if let Some(messages) = step.get_mut("prompt_template").and_then(Json::as_array_mut) {
            match messages.iter_mut().rev().find(|message| message.get("role").and_then(Json::as_str) == Some("user")) {
                Some(message) => {
                    let text = message.get("text").and_then(Json::as_str).unwrap_or_default().trim_end().to_owned();
                    message["text"] = json!(format!("{text}\n\n{line}"));
                }
                None => messages.push(json!({ "role": "user", "text": line })),
            }
        }
    }
    true
}

/// `flow_yaml` with a template map on each fill step that has none over a deck known to have no marks
/// and to repeat a slide per code, and the narrative step told to give each entry the deck's code.
pub(super) fn add_narrative_map(flow_yaml: String, files: &[ExampleFileInfo], language: Language) -> String {
    let Ok(Json::Object(mut document)) = serde_saphyr::from_str::<Json>(&flow_yaml) else { return flow_yaml };
    let Some(nodes) = document.get_mut("graph").and_then(|graph| graph.get_mut("nodes")).and_then(Json::as_array_mut)
    else {
        return flow_yaml;
    };
    // A map whose slide rule says no `match` fills nothing (the plugin refuses it: "slides[0].match must be a
    // mapping"): it goes, and the app writes its own for a deck it knows.
    let mut unmatched = 0;
    for step in nodes.iter_mut().filter(|node| node.get("type").and_then(Json::as_str) == Some(FILL)) {
        let without_match = step
            .pointer("/map/slides")
            .and_then(Json::as_array)
            .is_some_and(|slides| slides.iter().any(|slide| !slide.get("match").is_some_and(Json::is_object)));
        if without_match {
            if let Some(fields) = step.as_object_mut() {
                fields.remove("map");
                unmatched += 1;
            }
        }
    }
    let mut plans: Vec<(String, Json, String, Family)> = Vec::new();
    for step in nodes.iter().filter(|node| node.get("type").and_then(Json::as_str) == Some(FILL)) {
        let has_map = step.get("map").is_some_and(|map| !map.is_null() && map.as_str() != Some(""));
        let Some(id) = step.get("id").and_then(Json::as_str) else { continue };
        let Some(deck) = deck_of(step, nodes, files) else { continue };
        if !deck.deck_marks.as_ref().is_some_and(Vec::is_empty) {
            continue;
        }
        let Some(family) = deck.deck_facts.as_ref().and_then(family_of) else { continue };
        let Some((narrative, items)) = narrative_items(step) else { continue };
        let map = map_of(&family, &items);
        // A map the app wrote stays, and its narrative is told the codes again (a revision may drop them);
        // a map the model or the person wrote is theirs.
        // (its first rule is the app's: the tables rule that follows is the app's too)
        if has_map && !rule_is_the_narrative_rule(step.pointer("/map/slides/0"), &family, &items) {
            continue;
        }
        plans.push((id.to_owned(), map, narrative, family));
    }
    let mut added = 0;
    for (id, map, narrative, family) in plans {
        let before =
            nodes.iter().find(|node| node.get("id").and_then(Json::as_str) == Some(narrative.as_str())).cloned();
        if !tell_narrative(nodes, &narrative, &family, language) {
            continue;
        }
        let told = before
            != nodes.iter().find(|node| node.get("id").and_then(Json::as_str) == Some(narrative.as_str())).cloned();
        if let Some(step) = nodes.iter_mut().find(|node| node.get("id").and_then(Json::as_str) == Some(id.as_str())) {
            if step.pointer("/map/slides/0") != map.pointer("/slides/0") {
                // The rules after the first (the tables of the deck) are kept.
                let mut slides = map["slides"].as_array().cloned().unwrap_or_default();
                if let Some(rest) = step.pointer("/map/slides").and_then(Json::as_array) {
                    slides.extend(rest.iter().skip(1).cloned());
                }
                step["map"] = json!({ "version": 1, "slides": slides });
                added += 1;
            } else if told {
                added += 1;
            }
        }
    }
    if added == 0 && unmatched == 0 {
        return flow_yaml;
    }
    match serde_saphyr::to_string(&Json::Object(document)) {
        Ok(yaml) => {
            log::info!("{added} deck step(s) now have a template map for the narrative of each country");
            yaml
        }
        Err(error) => {
            log::warn!("could not write the document back after adding the deck map: {error}");
            flow_yaml
        }
    }
}

#[cfg(test)]
mod tests;
