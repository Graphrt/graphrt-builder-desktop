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

/// The sentence of the slide of each country that holds its table (`CRM converted 486 customers ... in sales.`): last
/// month's text stayed there, because only the slide with the labelled paragraphs was filled. It is found by its first
/// words (the slide has no other text but the title and the footer) and filled with the entry of the country.
/// The sentence of last month's slide of the first country that holds its table: the box the narrative's `status` fills.
pub(super) fn table_sentence<'a>(deck: &'a DeckFacts, family: &Family) -> Option<&'a String> {
    let code = family.codes.first()?;
    let title = family.title.replace("{{code}}", code);
    let slide =
        deck.slides.iter().find(|slide| slide.title.as_deref() == Some(title.as_str()) && !slide.tables.is_empty())?;
    slide
        .texts
        .iter()
        .find(|text| text.as_str() != title && !text.starts_with('\u{a9}') && text.split_whitespace().count() >= 6)
}

pub(super) fn insight_rule(deck: &DeckFacts, family: &Family, items: &str) -> Option<Json> {
    let sentence = table_sentence(deck, family)?;
    let start: Vec<&str> = sentence.split_whitespace().take(2).collect();
    Some(json!({
        "name": "sentence of each country",
        "for_each": items,
        "label": "{{title}}",
        "match": { "title": family.title, "has_table": true },
        "required": false,
        "shapes": [{ "find": { "starts_with": start.join(" ") }, "text": "{{status}}" }]
    }))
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

/// `slides` without a paragraph (`section`, `starts_with` or `index` of a box that `find` names, on slides with the same
/// title and list) that an earlier rule writes already: the rule of the app is first, so it is the one that stays. Round
/// 30's deck had the `Overall performance:` paragraph written twice (the app's and the model's) and the plugin flagged
/// `shape_missing` for each country: the second rule looks for a label that the first has replaced. A rule left with no
/// shape and no table goes.
fn without_repeated_paragraphs(slides: Vec<Json>) -> Vec<Json> {
    let mut written: Vec<(String, String, String)> = Vec::new();
    let mut kept: Vec<Json> = Vec::with_capacity(slides.len());
    for mut slide in slides {
        let place = format!(
            "{}|{}",
            slide.pointer("/match/title").map(Json::to_string).unwrap_or_default(),
            slide.get("for_each").map(Json::to_string).unwrap_or_default()
        );
        let had_shapes = slide.get("shapes").and_then(Json::as_array).is_some_and(|shapes| !shapes.is_empty());
        // A rule over the slides of one title (a title that the slide of the table and the slide of the paragraphs share)
        // reaches both: the box of the paragraphs is missing on the slide of the table, and that is not a flag.
        let broad = slide.get("for_each").is_some()
            && slide.get("match").is_some_and(|found| {
                found.get("title").is_some()
                    && ["contains", "has_table", "index", "lacks"].iter().all(|key| found.get(*key).is_none())
            });
        if broad {
            if let Some(shapes) = slide.get_mut("shapes").and_then(Json::as_array_mut) {
                for shape in shapes.iter_mut().filter(|shape| shape.get("required").is_none()) {
                    shape["required"] = json!(false);
                }
            }
        }
        if let Some(shapes) = slide.get_mut("shapes").and_then(Json::as_array_mut) {
            for shape in shapes.iter_mut() {
                let find = shape.get("find").map(Json::to_string).unwrap_or_default();
                let Some(paragraphs) = shape.get_mut("paragraphs").and_then(Json::as_array_mut) else { continue };
                paragraphs.retain(|paragraph| {
                    let which = ["section", "starts_with", "index"]
                        .iter()
                        .find_map(|key| paragraph.get(*key).map(|value| format!("{key}={value}")));
                    let Some(which) = which else { return true };
                    let key = (place.clone(), find.clone(), which);
                    if written.contains(&key) {
                        false
                    } else {
                        written.push(key);
                        true
                    }
                });
            }
            shapes.retain(|shape| {
                shape.get("paragraphs").and_then(Json::as_array).is_none_or(|paragraphs| !paragraphs.is_empty())
            });
        }
        let has_shapes = slide.get("shapes").and_then(Json::as_array).is_some_and(|shapes| !shapes.is_empty());
        let has_tables = slide.get("tables").and_then(Json::as_array).is_some_and(|tables| !tables.is_empty());
        // A rule whose only shapes were repeats is dropped; a rule that never had shapes (a table rule) stays.
        if had_shapes && !has_shapes && !has_tables {
            continue;
        }
        kept.push(slide);
    }
    kept
}

/// `flow_yaml` with no paragraph written twice in the map of a fill step (see [`without_repeated_paragraphs`]); the
/// document as it is when none is. Applied to the whole map after every rule is in, also for an agent built before.
pub(super) fn drop_repeated_paragraphs(flow_yaml: String) -> String {
    let Ok(Json::Object(mut document)) = serde_saphyr::from_str::<Json>(&flow_yaml) else { return flow_yaml };
    let Some(nodes) = document.get_mut("graph").and_then(|graph| graph.get_mut("nodes")).and_then(Json::as_array_mut)
    else {
        return flow_yaml;
    };
    let mut changed = false;
    for step in nodes.iter_mut().filter(|node| node.get("type").and_then(Json::as_str) == Some(FILL)) {
        let Some(slides) = step.pointer("/map/slides").and_then(Json::as_array).cloned() else { continue };
        let deduped = without_repeated_paragraphs(slides.clone());
        if deduped != slides {
            step["map"]["slides"] = Json::Array(deduped);
            changed = true;
        }
    }
    if !changed {
        return flow_yaml;
    }
    serde_saphyr::to_string(&Json::Object(document)).unwrap_or(flow_yaml)
}

/// The map of the app and the map of the model for one deck, as one map: every rule of the app, then every rule of the
/// model; where both write the same box or table (the same `find` on slides with the same `match`) the model's rule is
/// the one that stays. A slide only one of them has is kept as it is. Round 20's model wrote one rule for one paragraph
/// and the deck came out with last month's month, figures and tables: the app's rules for what it knows of the deck
/// (the slide of each country, the tables filled from the template workbook) were left out because a map existed.
pub(super) fn merge_maps(app: &Json, model: &Json) -> Json {
    let mut slides: Vec<Json> = app.get("slides").and_then(Json::as_array).cloned().unwrap_or_default();
    for theirs in model.get("slides").and_then(Json::as_array).cloned().unwrap_or_default() {
        let same =
            slides.iter().position(|ours| ours.get("match") == theirs.get("match") && theirs.get("match").is_some());
        let Some(at) = same else {
            slides.push(theirs);
            continue;
        };
        for field in ["shapes", "tables"] {
            let their_rules = theirs.get(field).and_then(Json::as_array).cloned().unwrap_or_default();
            if their_rules.is_empty() {
                continue;
            }
            let mut ours: Vec<Json> = slides[at].get(field).and_then(Json::as_array).cloned().unwrap_or_default();
            ours.retain(|rule| !their_rules.iter().any(|theirs| theirs.get("find") == rule.get("find")));
            ours.extend(their_rules);
            slides[at][field] = Json::Array(ours);
        }
    }
    json!({ "version": 1, "slides": without_repeated_paragraphs(slides) })
}

/// The value of the fill step that holds the month of the report (`{{#start.month#}}`): the one whose input is named
/// for a period. `None` when the step reads none.
fn period_value(step: &Json, nodes: &[Json]) -> Option<String> {
    let starts = nodes.iter().find(|node| node.get("type").and_then(Json::as_str) == Some("start"))?;
    let inputs: Vec<&str> = starts
        .get("variables")?
        .as_array()?
        .iter()
        .filter_map(|variable| variable.get("variable")?.as_str())
        .filter(|name| ["month", "bulan", "period", "periode"].iter().any(|word| name.to_lowercase().contains(word)))
        .collect();
    step.get("values")?.as_object()?.iter().find_map(|(key, value)| {
        let reference = value.as_str()?.trim().strip_prefix("{{#start.")?.strip_suffix("#}}")?;
        inputs.contains(&reference).then(|| key.clone())
    })
}

/// The rules that put the month of the report where the deck names a month or a year (a box whose whole text is
/// "September 2026"): one per such box, on its slide. Last month's name left in a title is the first thing a reader of
/// the deck sees (round 20: the title slide kept "September 2026" over October's numbers).
fn period_rules(facts: &DeckFacts, key: &str) -> Vec<Json> {
    let mut rules = Vec::new();
    for slide in &facts.slides {
        let boxes: Vec<&String> = slide
            .texts
            .iter()
            .filter(|text| {
                text.trim().chars().count() <= 40 && super::deck_stale::names_a_period(text) && !text.contains('\n')
            })
            .collect();
        if boxes.is_empty() {
            continue;
        }
        rules.push(json!({
            "name": format!("the month on slide {}", slide.number),
            "match": { "index": slide.number },
            "required": false,
            "shapes": boxes.iter().map(|text| json!({
                "find": { "text": text.trim() },
                "text": format!("{{{{{key}}}}}"),
                "optional": true
            })).collect::<Vec<_>>()
        }));
    }
    rules
}

/// The name of the value that gives the fill step the entries of the narrative, when the app gives it.
const ITEMS_KEY: &str = "items";

/// The narrative step a fill step reads (`{{#write.structured_output.summary#}}`) and the reference to its entries
/// (`{{#write.structured_output.items#}}`), when that step writes entries (a list of objects with a `title`).
fn items_to_give(step: &Json, nodes: &[Json]) -> Option<(String, String)> {
    let values = step.get("values")?.as_object()?;
    if values.contains_key(ITEMS_KEY) {
        return None;
    }
    let narrative = values.values().find_map(|value| {
        let reference = value.as_str()?.trim().strip_prefix("{{#")?.strip_suffix("#}}")?;
        let (id, field) = reference.split_once('.')?;
        field.starts_with("structured_output.").then(|| id.to_owned())
    })?;
    let node = nodes.iter().find(|node| node.get("id").and_then(Json::as_str) == Some(narrative.as_str()))?;
    let (field, _) = node
        .pointer("/structured_output/schema/properties")?
        .as_object()?
        .iter()
        .find(|(_, property)| property.pointer("/items/properties/title").is_some())?;
    Some((narrative.clone(), format!("{{{{#{narrative}.structured_output.{field}#}}}}")))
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
    let mut plans: Vec<(String, Json, String, Family, Option<String>, bool)> = Vec::new();
    for step in nodes.iter().filter(|node| node.get("type").and_then(Json::as_str) == Some(FILL)) {
        let has_map = step.get("map").is_some_and(|map| !map.is_null() && map.as_str() != Some(""));
        let Some(id) = step.get("id").and_then(Json::as_str) else { continue };
        let Some(deck) = deck_of(step, nodes, files) else { continue };
        if !deck.deck_marks.as_ref().is_some_and(Vec::is_empty) {
            continue;
        }
        let Some(family) = deck.deck_facts.as_ref().and_then(family_of) else { continue };
        // The entries of the narrative are a value of the step; a step that was not given them is given them, so
        // the app's rule for the slide of each country can read them.
        let (narrative, items, gives_items) = match narrative_items(step) {
            Some((narrative, items)) => (narrative, items, None),
            None => match items_to_give(step, nodes) {
                Some((narrative, reference)) => (narrative, ITEMS_KEY.to_owned(), Some(reference)),
                None => continue,
            },
        };
        let mut map = map_of(&family, &items);
        if let (Some(rule), Some(slides)) = (
            deck.deck_facts.as_ref().and_then(|facts| insight_rule(facts, &family, &items)),
            map.get_mut("slides").and_then(Json::as_array_mut),
        ) {
            slides.push(rule);
        }
        if let (Some(key), Some(facts)) = (period_value(step, nodes), deck.deck_facts.as_ref()) {
            let rules = period_rules(facts, &key);
            if let Some(slides) = map.get_mut("slides").and_then(Json::as_array_mut) {
                slides.extend(rules);
            }
        }
        let mut merged = false;
        // A map the app wrote stays, and its narrative is told the codes again (a revision may drop them). A map
        // the model or the person wrote is merged with the app's: theirs wins where both write the same box.
        if has_map && !rule_is_the_narrative_rule(step.pointer("/map/slides/0"), &family, &items) {
            if let Some(theirs) = step.get("map").filter(|map| map.is_object()) {
                map = merge_maps(&map, theirs);
                merged = true;
            } else {
                continue;
            }
        }
        plans.push((id.to_owned(), map, narrative, family, gives_items, merged));
    }
    let mut added = 0;
    for (id, map, narrative, family, gives_items, merged) in plans {
        let before =
            nodes.iter().find(|node| node.get("id").and_then(Json::as_str) == Some(narrative.as_str())).cloned();
        if !tell_narrative(nodes, &narrative, &family, language) {
            continue;
        }
        let told = before
            != nodes.iter().find(|node| node.get("id").and_then(Json::as_str) == Some(narrative.as_str())).cloned();
        if let Some(step) = nodes.iter_mut().find(|node| node.get("id").and_then(Json::as_str) == Some(id.as_str())) {
            if let (Some(reference), Some(values)) = (gives_items, step.get_mut("values").and_then(Json::as_object_mut))
            {
                values.insert(ITEMS_KEY.to_owned(), Json::String(reference));
                added += 1;
            }
            if merged {
                // The map of the app and the map of the model, as one (the model's wins where both write a box).
                step["map"] = map.clone();
                added += 1;
            } else if step.pointer("/map/slides/0") != map.pointer("/slides/0") {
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
