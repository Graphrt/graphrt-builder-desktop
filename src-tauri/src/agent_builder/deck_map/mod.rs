//! A template map the model wrote for a deck with no `{{marks}}`, checked against the deck.
//!
//! `pptx-template.fill` puts values in a deck that has no marks by a template map: which slide,
//! box, paragraph and table row each value goes to. A retest built the deck step with no map, and
//! the run finished with a deck identical to the template. The structure of the example deck now
//! names its titles, its tables' headers and row names and its labelled paragraphs, so the model
//! can write the map from them; this module checks the map against the same deck before the draft
//! is accepted, so a map cannot name a place the deck does not have, ask for a value the step does
//! not give, or fill nothing:
//!
//! - every key is one the plugin knows (it refuses the others when it runs);
//! - every slide, table, row, box and paragraph the map names is found in the deck;
//! - every `{{value}}` it reads is a `values` key of the step (or a field of the rows of the list
//!   a `for_each` rule goes through, when the SQL that makes the list says what they are);
//! - the map reaches at least one cell or box of the deck.
//!
//! The map is part of the agent's document (`map:` is an object), so it is versioned and undone
//! with the rest; the app writes it to a file in the agent's folder when a run starts
//! ([`crate::deck_map`]), because the plugin reads a map from a file.

use std::collections::BTreeSet;

use regex::Regex;
use serde_json::Value as Json;

use super::file_structure::{DeckFacts, ExampleFileInfo, SlideFacts, TableFacts};

const ROOT_KEYS: &[&str] = &["version", "qc_prefix", "slides"];
const SLIDE_KEYS: &[&str] =
    &["name", "match", "for_each", "label", "duplicate", "group", "when", "required", "shapes", "tables", "checks"];
const MATCH_KEYS: &[&str] = &["index", "title", "contains", "lacks", "has_table"];
const FIND_KEYS: &[&str] = &["text", "starts_with", "contains", "pattern", "alt_pattern", "near"];
const SHAPE_KEYS: &[&str] = &[
    "find",
    "variant",
    "text",
    "replace",
    "paragraphs",
    "anchor",
    "inset_top",
    "space_before",
    "underfill",
    "required",
    "optional",
    "flag_if_changed",
];
const PARAGRAPH_KEYS: &[&str] =
    &["index", "starts_with", "after", "section", "text", "expect", "message", "required", "optional"];
const TABLE_KEYS: &[&str] = &["find", "label_column", "first_column", "rows", "required"];
const CHECK_KEYS: &[&str] = &["find", "stacked", "code", "severity", "message"];

/// What a map does to a deck.
#[derive(Debug, Default, PartialEq, Eq)]
pub(super) struct Reading {
    /// What the map names that the deck does not have, in words.
    pub unmatched: Vec<String>,
    /// How many table rows, boxes and paragraphs the map reaches.
    pub touched: usize,
    /// The `{{values}}` the map reads: the `for_each` list it is inside (if any) and the first name.
    pub references: Vec<(Option<String>, String)>,
    /// The keys the plugin does not know, as `where: key`.
    pub unknown_keys: Vec<String>,
}

/// `text` as a pattern: each `{{...}}` stands for any text, the rest is literal, case is ignored.
fn pattern_of(text: &str, whole: bool) -> Option<Regex> {
    let mut pattern = String::new();
    let mut rest = text.trim();
    while let Some(start) = rest.find("{{") {
        pattern.push_str(&regex::escape(&rest[..start]));
        let after = &rest[start + 2..];
        let Some(end) = after.find("}}") else { break };
        pattern.push_str(".+?");
        rest = &after[end + 2..];
    }
    pattern.push_str(&regex::escape(rest));
    let pattern = if whole { format!("^{pattern}$") } else { pattern };
    Regex::new(&format!("(?is){pattern}")).ok()
}

pub(super) fn matches_whole(pattern: &str, text: &str) -> bool {
    pattern_of(pattern, true).is_some_and(|regex| regex.is_match(text.trim()))
}

pub(super) fn matches_inside(pattern: &str, text: &str) -> bool {
    pattern_of(pattern, false).is_some_and(|regex| regex.is_match(text))
}

pub(super) fn matches_start(pattern: &str, text: &str) -> bool {
    pattern_of(pattern, false).and_then(|regex| regex.find(text.trim())).is_some_and(|found| found.start() == 0)
}

pub(super) fn text_of<'a>(value: &'a Json, key: &str) -> Option<&'a str> {
    value.get(key).and_then(Json::as_str)
}

pub(super) fn slide_matches(slide: &SlideFacts, rule: &Json) -> bool {
    let Some(condition) = rule.get("match") else { return true };
    if let Some(index) = condition.get("index").and_then(Json::as_u64) {
        if usize::try_from(index).ok() != Some(slide.number) {
            return false;
        }
    }
    if let Some(title) = text_of(condition, "title") {
        if !slide.texts.iter().any(|text| matches_whole(title, text)) {
            return false;
        }
    }
    if let Some(contains) = text_of(condition, "contains") {
        if !slide.texts.iter().any(|text| matches_inside(contains, text)) {
            return false;
        }
    }
    if let Some(lacks) = text_of(condition, "lacks") {
        if slide.texts.iter().any(|text| matches_inside(lacks, text)) {
            return false;
        }
    }
    match condition.get("has_table").and_then(Json::as_bool) {
        Some(wanted) => wanted == !slide.tables.is_empty(),
        None => true,
    }
}

/// Whether one box of the slide is found by `find` (`text`, `starts_with`, `contains`, `pattern`).
pub(super) fn found_box(slide: &SlideFacts, find: &Json) -> bool {
    slide.texts.iter().any(|text| {
        text_of(find, "text").is_none_or(|wanted| matches_inside(wanted, text))
            && text_of(find, "starts_with").is_none_or(|wanted| matches_start(wanted, text))
            && text_of(find, "contains").is_none_or(|wanted| matches_inside(wanted, text))
            && text_of(find, "pattern").is_none_or(|wanted| {
                // A JavaScript pattern: one Rust cannot read is left to the plugin.
                Regex::new(wanted).map_or(true, |regex| regex.is_match(text.trim()))
            })
    })
}

fn is_optional(spec: &Json) -> bool {
    spec.get("optional").and_then(Json::as_bool) == Some(true)
        || spec.get("required").and_then(Json::as_bool) == Some(false)
}

fn describe(find: &Json) -> String {
    FIND_KEYS
        .iter()
        .filter_map(|key| text_of(find, key).map(|value| format!("{key} \"{value}\"")))
        .collect::<Vec<_>>()
        .join(", ")
}

fn check_keys(value: &Json, allowed: &[&str], place: &str, found: &mut Vec<String>) {
    if let Some(fields) = value.as_object() {
        for key in fields.keys().filter(|key| !allowed.contains(&key.as_str())) {
            found.push(format!("{place}: `{key}`"));
        }
    }
}

fn collect_references(value: &Json, list: &Option<String>, found: &mut Vec<(Option<String>, String)>) {
    match value {
        Json::String(text) => {
            let mut rest = text.as_str();
            while let Some(start) = rest.find("{{") {
                let after = &rest[start + 2..];
                let Some(end) = after.find("}}") else { break };
                let inner = after[..end].trim();
                // `{{list:highlights}}` and `{{table:rows}}` name the value after the colon.
                let name = inner.split_once(':').map_or(inner, |(_, rest)| rest);
                let root = name.split(['.', '[']).next().unwrap_or_default().trim();
                if !root.is_empty() {
                    found.push((list.clone(), root.to_owned()));
                }
                rest = &after[end + 2..];
            }
        }
        Json::Array(items) => items.iter().for_each(|item| collect_references(item, list, found)),
        Json::Object(fields) => fields.values().for_each(|item| collect_references(item, list, found)),
        _ => {}
    }
}

/// What `map` reaches in `deck`.
pub(super) fn read_map(map: &Json, deck: &DeckFacts) -> Reading {
    let mut reading = Reading::default();
    check_keys(map, ROOT_KEYS, "the map", &mut reading.unknown_keys);
    let Some(rules) = map.get("slides").and_then(Json::as_array) else {
        reading.unmatched.push("`slides`: the map names no slide".to_owned());
        return reading;
    };
    for (index, rule) in rules.iter().enumerate() {
        let place = format!("slides[{index}]");
        check_keys(rule, SLIDE_KEYS, &place, &mut reading.unknown_keys);
        if let Some(condition) = rule.get("match") {
            check_keys(condition, MATCH_KEYS, &format!("{place}.match"), &mut reading.unknown_keys);
        }
        let list = rule
            .get("for_each")
            .and_then(Json::as_str)
            .map(|name| name.trim().trim_start_matches("{{").trim_end_matches("}}").trim().to_owned());
        if let Some(name) = &list {
            reading.references.push((None, name.clone()));
        }
        collect_references(
            &Json::Array(
                ["match", "label", "when", "shapes", "tables", "checks"]
                    .iter()
                    .filter_map(|key| rule.get(*key).cloned())
                    .collect(),
            ),
            &list,
            &mut reading.references,
        );
        let slides: Vec<&SlideFacts> = deck.slides.iter().filter(|slide| slide_matches(slide, rule)).collect();
        let named = rule.get("match").map_or_else(|| "any slide".to_owned(), describe_match);
        if slides.is_empty() {
            if !is_optional(rule) {
                reading.unmatched.push(format!("{place}: no slide has {named}"));
            }
            continue;
        }
        for (table_index, spec) in rule.get("tables").and_then(Json::as_array).into_iter().flatten().enumerate() {
            let place = format!("{place}.tables[{table_index}]");
            check_keys(spec, TABLE_KEYS, &place, &mut reading.unknown_keys);
            read_table(spec, &slides, &place, &mut reading);
        }
        for (shape_index, spec) in rule.get("shapes").and_then(Json::as_array).into_iter().flatten().enumerate() {
            let place = format!("{place}.shapes[{shape_index}]");
            check_keys(spec, SHAPE_KEYS, &place, &mut reading.unknown_keys);
            read_shape(spec, &slides, &place, &mut reading);
        }
        for (check_index, spec) in rule.get("checks").and_then(Json::as_array).into_iter().flatten().enumerate() {
            check_keys(spec, CHECK_KEYS, &format!("{place}.checks[{check_index}]"), &mut reading.unknown_keys);
        }
    }
    reading
}

fn describe_match(condition: &Json) -> String {
    let parts: Vec<String> = MATCH_KEYS
        .iter()
        .filter_map(|key| {
            condition.get(*key).map(|value| match value.as_str() {
                Some(text) => format!("{key} \"{text}\""),
                None => format!("{key} {value}"),
            })
        })
        .collect();
    parts.join(", ")
}

fn read_table(spec: &Json, slides: &[&SlideFacts], place: &str, reading: &mut Reading) {
    if let Some(find) = spec.get("find") {
        check_keys(find, FIND_KEYS, &format!("{place}.find"), &mut reading.unknown_keys);
    }
    let wanted = spec.pointer("/find/contains").and_then(Json::as_str);
    let tables: Vec<&TableFacts> = slides
        .iter()
        .flat_map(|slide| &slide.tables)
        .filter(|table| {
            wanted.is_none_or(|wanted| table.cells.iter().flatten().any(|cell| matches_inside(wanted, cell)))
        })
        .collect();
    if tables.is_empty() {
        if !is_optional(spec) {
            let named = wanted.map_or_else(|| "a table".to_owned(), |text| format!("a table with \"{text}\""));
            reading.unmatched.push(format!("{place}: the matched slides have no {named}"));
        }
        return;
    }
    let column =
        spec.get("label_column").and_then(Json::as_u64).map_or(1, |column| usize::try_from(column).unwrap_or(1));
    let Some(rows) = spec.get("rows").and_then(Json::as_object) else { return };
    for (label, row) in rows {
        let found = tables.iter().any(|table| {
            table
                .cells
                .iter()
                .any(|cells| cells.get(column.saturating_sub(1)).is_some_and(|cell| matches_whole(label, cell)))
        });
        if found {
            reading.touched += 1;
        } else if !is_optional(row) && !is_optional(spec) {
            reading.unmatched.push(format!("{place}: no row named \"{label}\" in column {column}"));
        }
    }
}

fn read_shape(spec: &Json, slides: &[&SlideFacts], place: &str, reading: &mut Reading) {
    let Some(find) = spec.get("find") else { return };
    check_keys(find, FIND_KEYS, &format!("{place}.find"), &mut reading.unknown_keys);
    if find.get("alt_pattern").is_some() || find.get("near").is_some() {
        // Pictures and positions are not in the deck's facts: left to the plugin.
        reading.touched += 1;
        return;
    }
    if !slides.iter().any(|slide| found_box(slide, find)) {
        if !is_optional(spec) {
            reading.unmatched.push(format!("{place}: no text box with {}", describe(find)));
        }
        return;
    }
    reading.touched += 1;
    for (index, paragraph) in spec.get("paragraphs").and_then(Json::as_array).into_iter().flatten().enumerate() {
        check_keys(paragraph, PARAGRAPH_KEYS, &format!("{place}.paragraphs[{index}]"), &mut reading.unknown_keys);
        let Some(label) =
            ["after", "starts_with", "section"].iter().find_map(|key| text_of(paragraph, key).map(|text| (*key, text)))
        else {
            continue;
        };
        let present = slides.iter().any(|slide| slide.texts.iter().any(|text| matches_start(label.1, text)));
        if present {
            reading.touched += 1;
        } else if !is_optional(paragraph) && !is_optional(spec) {
            reading.unmatched.push(format!("{place}.paragraphs[{index}]: no paragraph starts with \"{}\"", label.1));
        }
    }
}

/// What the deck has, for the model and the person: its titles, table layouts and labels, once each.
pub(super) fn places_of(deck: &DeckFacts) -> String {
    let mut titles: BTreeSet<&str> = BTreeSet::new();
    let mut tables: Vec<String> = Vec::new();
    let mut labels: BTreeSet<&str> = BTreeSet::new();
    for slide in &deck.slides {
        if let Some(title) = slide.title.as_deref() {
            titles.insert(title);
        }
        for table in &slide.tables {
            let header = table.cells.first().map(|row| row.join(" | ")).unwrap_or_default();
            let layout = format!("a table with the header {header} and the rows {}", table.row_labels().join(", "));
            if !tables.contains(&layout) {
                tables.push(layout);
            }
        }
        labels.extend(
            slide.texts.iter().map(String::as_str).filter(|text| text.ends_with(':') && text.chars().count() <= 40),
        );
    }
    let mut parts = Vec::new();
    if !titles.is_empty() {
        parts.push(format!(
            "slide titles {}",
            titles.iter().take(8).map(|t| format!("\"{t}\"")).collect::<Vec<_>>().join(", ")
        ));
    }
    parts.extend(tables.into_iter().take(6));
    if !labels.is_empty() {
        parts.push(format!(
            "labelled paragraphs {}",
            labels.iter().take(10).map(|t| format!("\"{t}\"")).collect::<Vec<_>>().join(", ")
        ));
    }
    parts.join("; ")
}

/// The tables of the deck, one line per layout: its header and its row names.
pub(super) fn table_layouts(deck: &DeckFacts) -> Vec<String> {
    let mut layouts: Vec<String> = Vec::new();
    for table in deck.slides.iter().flat_map(|slide| &slide.tables) {
        let header = table.cells.first().map(|row| row.join(" | ")).unwrap_or_default();
        let layout = format!("a table with the header {header} and the rows {}", table.row_labels().join(", "));
        if !layouts.contains(&layout) {
            layouts.push(layout);
        }
    }
    layouts
}

/// The numbers the draft's SQL steps give, as `fact (field, field)`, for asking which goes where.
pub(super) fn numbers_of(flow_yaml: &str) -> Vec<String> {
    let Ok(document) = serde_saphyr::from_str::<Json>(flow_yaml) else { return Vec::new() };
    let Some(nodes) = document.pointer("/graph/nodes").and_then(Json::as_array) else { return Vec::new() };
    let mut found = Vec::new();
    for step in nodes.iter().filter(|node| node.get("type").and_then(Json::as_str) == Some("duckdb.query")) {
        let Some(id) = step.get("id").and_then(Json::as_str) else { continue };
        for (key, fields) in super::entity_grain::facts_of(nodes, id).unwrap_or_default() {
            let text = if fields.is_empty() { key } else { format!("{key} ({})", fields.join(", ")) };
            if !found.contains(&text) {
                found.push(text);
            }
        }
    }
    found.truncate(12);
    found
}

fn is_fill(node: &Json) -> bool {
    node.get("type").and_then(Json::as_str) == Some("pptx-template.fill")
}

/// The problem to send back when a fill step's map (written in the document as an object) names
/// what the deck lacks, reads values the step does not give, uses keys the plugin does not know or
/// fills nothing; `None` otherwise, and for a map that is a file the person made (a text).
pub(super) fn map_problem(flow_yaml: &str, files: &[ExampleFileInfo]) -> Option<String> {
    let document: Json = serde_saphyr::from_str(flow_yaml).ok()?;
    let nodes = document.pointer("/graph/nodes")?.as_array()?;
    let mut problems = Vec::new();
    for step in nodes.iter().filter(|node| is_fill(node)) {
        let id = step.get("id").and_then(Json::as_str).unwrap_or("?");
        // A map written as a text is the map it holds, whether it is YAML over several lines or JSON on one (round 27's
        // p1 ended with `map: '{"version":1,...}'` that nothing took for a map: the run stopped with "No file at").
        let inline = step.get("map").and_then(crate::deck_map::inline_map);
        // A map that is a list (a model wrote the rules of one slide as the whole map, round 20; the same list written
        // as text, round 23) is no map.
        if inline.as_ref().is_some_and(Json::is_array) {
            problems.push(format!(
                "the map of step `{id}` is a list: a template map is a mapping with `version: 1` and `slides:`, where \
                 each slide has a `match` (`index`, `title`, `contains`) and `shapes` or `tables`; each shape has a \
                 `find` (`starts_with`, `contains`, `pattern`) and `text` or `paragraphs`. Write the rules you have \
                 under `slides[].shapes`"
            ));
            continue;
        }
        // A text that looks like a map and is none (a path never has a line break or starts with a brace).
        if let Some(text) = step.get("map").and_then(Json::as_str) {
            if inline.is_none() && (text.contains('\n') || text.trim_start().starts_with(['{', '['])) {
                problems.push(format!(
                    "the map of step `{id}` is a text that is neither the path of a file nor a map written in YAML or \
                     JSON, so the run would stop with \"No file at\". Write the map as a mapping in the document (`map:` \
                     with `version: 1` and `slides:` under it)"
                ));
                continue;
            }
        }
        let Some(map) = inline.filter(Json::is_object) else { continue };
        let Some(deck) = super::deck_places::deck_of(step, nodes, files) else { continue };
        let Some(facts) = deck.deck_facts.as_ref() else { continue };
        let reading = read_map(&map, facts);
        let mut found: Vec<String> = Vec::new();
        if !reading.unknown_keys.is_empty() {
            found.push(format!("the plugin does not know {}", reading.unknown_keys.join(", ")));
        }
        if !reading.unmatched.is_empty() {
            found.push(format!(
                "the deck `{}` has no place for: {}. It has: {}",
                deck.name,
                reading.unmatched.join("; "),
                places_of(facts)
            ));
        }
        found.extend(reference_problems(step, nodes, &reading));
        found.extend(same_slides_for_each_entry(&map));
        if found.is_empty() && reading.touched == 0 {
            found.push(format!(
                "it reaches no table row, box or paragraph of the deck `{}`, so the deck would come out as the template. \
                 The deck has: {}",
                deck.name,
                places_of(facts)
            ));
        }
        if !found.is_empty() {
            problems.push(format!("the map of step `{id}`: {}", found.join(". Also: ")));
        }
    }
    (!problems.is_empty()).then(|| problems.join("; "))
}

/// The slide rules that repeat for each entry of a list (`for_each`) and name no value of the entry in their `match` or
/// their `find`: every entry writes the same slides, and the last entry's text is left on all of them. Item 374's round
/// 2: a repair wrote `match: { contains: "CRM Contributions" }` for each country, and Vietnam's paragraph was on the
/// slides of all five markets; only the check after the build caught it, at the cost of a fix round.
fn same_slides_for_each_entry(map: &Json) -> Vec<String> {
    let names_an_entry = |value: Option<&Json>| value.is_some_and(|value| value.to_string().contains("{{"));
    map.get("slides")
        .and_then(Json::as_array)
        .into_iter()
        .flatten()
        .enumerate()
        .filter(|(_, rule)| rule.get("for_each").and_then(Json::as_str).is_some_and(|list| !list.trim().is_empty()))
        .filter(|(_, rule)| rule.get("match").is_some_and(|found| found.get("index").is_none()))
        .filter(|(_, rule)| {
            let finds: Vec<&Json> = ["shapes", "tables"]
                .iter()
                .filter_map(|key| rule.get(*key).and_then(Json::as_array))
                .flatten()
                .filter_map(|place| place.get("find"))
                .collect();
            !names_an_entry(rule.get("match")) && !finds.iter().any(|find| names_an_entry(Some(find)))
        })
        .map(|(at, rule)| {
            let list = rule.get("for_each").and_then(Json::as_str).unwrap_or_default();
            let name = rule
                .get("name")
                .and_then(Json::as_str)
                .map_or_else(|| format!("slides[{at}]"), |name| format!("`{name}`"));
            format!(
                "the slide rule {name} repeats for each entry of `{list}` but its `match` names no value of the entry, \
                 so every entry writes the same slides and the last entry's text is left on all of them: put the \
                 entry's value in `match.title` (such as `{{{{code}}}}` where the title names the market)"
            )
        })
        .collect()
}

/// The values a map reads that the step does not give.
fn reference_problems(step: &Json, nodes: &[Json], reading: &Reading) -> Vec<String> {
    let values = step.get("values").and_then(Json::as_object);
    let keys: BTreeSet<&str> = values.map(|values| values.keys().map(String::as_str).collect()).unwrap_or_default();
    let mut problems = Vec::new();
    for (list, root) in &reading.references {
        match list {
            None => {
                if !keys.contains(root.as_str()) {
                    problems.push(format!(
                        "it reads `{root}`, which is not a key of the step's `values` ({})",
                        keys.iter().map(|key| format!("`{key}`")).collect::<Vec<_>>().join(", ")
                    ));
                }
            }
            Some(list) => {
                // Inside a `for_each` rule a name is a field of the item; when the SQL that makes the
                // list says its fields, a name outside them is a column the query does not have.
                let Some(fields) = item_fields(values, list, nodes) else { continue };
                if !fields.iter().any(|field| field == root) && !keys.contains(root.as_str()) {
                    problems.push(format!(
                        "it reads `{root}` for each item of `{list}`, but the rows of `{list}` have only {}",
                        fields.iter().map(|field| format!("`{field}`")).collect::<Vec<_>>().join(", ")
                    ));
                }
            }
        }
    }
    problems.sort();
    problems.dedup();
    problems
}

/// The fields of the items of `list` when the step's `values.<list>` is a fact of a `duckdb.query`
/// step (`{{#step.data.value.key#}}`) whose SQL names them.
fn item_fields(values: Option<&serde_json::Map<String, Json>>, list: &str, nodes: &[Json]) -> Option<Vec<String>> {
    let reference = values?.get(list)?.as_str()?;
    let path = reference.trim().strip_prefix("{{#")?.strip_suffix("#}}")?;
    let parts: Vec<&str> = path.split('.').collect();
    let [step, "data", "value", key] = parts.as_slice() else { return None };
    let facts = super::entity_grain::facts_of(nodes, step)?;
    let fields = facts.into_iter().find(|(name, _)| name == key)?.1;
    (!fields.is_empty()).then_some(fields)
}

#[cfg(test)]
mod tests;
