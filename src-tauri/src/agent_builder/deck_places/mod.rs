//! A deck step needs places to fill.
//!
//! A fifth retest built `pptx-template.fill` over last month's deck, which has no `{{marks}}`, with
//! no template map. The run "succeeded" with a deck identical to the template: the plugin fills
//! what the marks or the map point at and says nothing about values that have no place. The deck's
//! marks are known when the agent is built (`ExampleFileInfo::deck_marks`), so the build tells the
//! person when the values have no place in the deck, and the run flags a deck whose table cells
//! did not change.
//!
//! `replaced` in the plugin's result is not a sign of this: it only says that an earlier deck of
//! the same name was overwritten.

use std::collections::BTreeSet;

use regex::Regex;
use serde_json::{json, Value as Json};

use super::file_structure::ExampleFileInfo;
use super::language::Language;

const FILL: &str = "pptx-template.fill";

/// What is wrong with the places of one fill step.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) enum Gap {
    /// The deck has no marks and the step has no template map.
    NoMarks { step: String, deck: String },
    /// The deck has marks, and the step gives none of them a value.
    NoneMatch { step: String, deck: String, marks: Vec<String>, keys: Vec<String> },
    /// The step has a map object that reaches no table, and the deck has tables: their numbers
    /// have no place (the app's map writes the narrative of each country and no more).
    TablesLeft { step: String, deck: String },
}

fn is_fill(node: &Json) -> bool {
    node.get("type").and_then(Json::as_str) == Some(FILL)
}

fn has_map(step: &Json) -> bool {
    step.get("map").is_some_and(|map| !map.is_null() && map.as_str() != Some(""))
}

/// The example deck a fill step reads: the one the label of its `start` input names, or the only
/// deck attached.
pub(super) fn deck_of<'a>(step: &Json, nodes: &[Json], files: &'a [ExampleFileInfo]) -> Option<&'a ExampleFileInfo> {
    let decks: Vec<&ExampleFileInfo> = files.iter().filter(|file| file.deck_marks.is_some()).collect();
    let template = step.get("template").and_then(Json::as_str).unwrap_or_default();
    let variable = Regex::new(r"\{\{#start\.(\w+)#\}\}").ok()?.captures(template).map(|found| found[1].to_owned());
    if let Some(variable) = variable {
        let label = nodes
            .iter()
            .find(|node| node.get("type").and_then(Json::as_str) == Some("start"))
            .and_then(|start| start.get("variables")?.as_array())
            .and_then(|variables| {
                variables.iter().find(|entry| entry.get("variable").and_then(Json::as_str) == Some(variable.as_str()))
            })
            .and_then(|entry| entry.get("label")?.as_str())
            .map(str::to_lowercase);
        if let Some(label) = label {
            if let Some(deck) = decks.iter().find(|deck| label.contains(&deck.name.to_lowercase())) {
                return Some(deck);
            }
        }
    }
    (decks.len() == 1).then(|| decks[0])
}

/// The first name of a mark: `{{list:highlights}}` and `{{store.name}}` read `highlights` and `store`.
fn mark_root(mark: &str) -> String {
    let inner = mark.trim().trim_start_matches('{').trim_end_matches('}').trim();
    let inner = inner.split_once(':').map_or(inner, |(_, rest)| rest);
    inner.split(['.', '[']).next().unwrap_or_default().trim().to_owned()
}

/// The places the fill steps of `flow_yaml` lack, against the decks in `files`. Decks that are not
/// attached, or kept before their marks were read, are not judged.
pub(super) fn gaps(flow_yaml: &str, files: &[ExampleFileInfo]) -> Vec<Gap> {
    let Ok(document) = serde_saphyr::from_str::<Json>(flow_yaml) else { return Vec::new() };
    let Some(nodes) = document.pointer("/graph/nodes").and_then(Json::as_array) else { return Vec::new() };
    let mut found = Vec::new();
    for step in nodes.iter().filter(|node| is_fill(node)) {
        if has_map(step) {
            let Some(deck) = deck_of(step, nodes, files) else { continue };
            let reaches_a_table = step
                .get("map")
                .and_then(|map| map.get("slides")?.as_array())
                .is_some_and(|rules| rules.iter().any(|rule| rule.get("tables").is_some()));
            let has_tables =
                deck.deck_facts.as_ref().is_some_and(|facts| !super::deck_map::table_layouts(facts).is_empty());
            if step.get("map").is_some_and(Json::is_object) && !reaches_a_table && has_tables {
                let id = step.get("id").and_then(Json::as_str).unwrap_or("?").to_owned();
                found.push(Gap::TablesLeft { step: id, deck: deck.name.clone() });
            }
            continue;
        }
        let Some(deck) = deck_of(step, nodes, files) else { continue };
        let Some(marks) = deck.deck_marks.as_ref() else { continue };
        let id = step.get("id").and_then(Json::as_str).unwrap_or("?").to_owned();
        if marks.is_empty() {
            found.push(Gap::NoMarks { step: id, deck: deck.name.clone() });
            continue;
        }
        let Some(values) = step.get("values").and_then(Json::as_object) else { continue };
        let keys: BTreeSet<&str> = values.keys().map(String::as_str).collect();
        let roots: BTreeSet<String> = marks.iter().map(|mark| mark_root(mark)).collect();
        if !roots.iter().any(|root| keys.contains(root.as_str())) {
            found.push(Gap::NoneMatch {
                step: id,
                deck: deck.name.clone(),
                marks: marks.clone(),
                keys: keys.iter().map(|key| (*key).to_owned()).collect(),
            });
        }
    }
    found
}

/// The problem to send back to the model: values that name none of the deck's marks. A deck
/// without marks is not sent back (the model cannot write marks into the person's file); it is
/// asked about, see [`question`].
pub(super) fn mismatch_problem(flow_yaml: &str, files: &[ExampleFileInfo]) -> Option<String> {
    let problems: Vec<String> = gaps(flow_yaml, files)
        .into_iter()
        .filter_map(|gap| match gap {
            Gap::NoneMatch { step, deck, marks, keys } => Some(format!(
                "step `{step}` fills `{deck}`, whose marks are {}, but its `values` are named {}: none of them is \
                 a mark of the deck, so the deck would come out as the template. Name the values after the marks \
                 (`{{{{month}}}}` reads `month`, `{{{{list:highlights}}}}` reads `highlights`)",
                marks.join(" "),
                keys.iter().map(|key| format!("`{key}`")).collect::<Vec<_>>().join(", ")
            )),
            Gap::NoMarks { .. } | Gap::TablesLeft { .. } => None,
        })
        .collect();
    (!problems.is_empty()).then(|| problems.join("; "))
}

/// A question for the person, one per deck that cannot be filled as it is.
pub(super) fn questions(flow_yaml: &str, files: &[ExampleFileInfo], language: Language) -> Vec<String> {
    let mut decks: Vec<String> = Vec::new();
    let mut asked = Vec::new();
    for gap in gaps(flow_yaml, files) {
        let (deck, text) = match (&gap, language) {
            (Gap::NoMarks { deck, .. }, _) => {
                let found = files
                    .iter()
                    .find(|file| file.name == *deck)
                    .and_then(|file| file.deck_facts.as_ref())
                    .map(super::deck_map::places_of)
                    .filter(|places| !places.is_empty());
                let numbers = super::deck_map::numbers_of(flow_yaml);
                (deck.clone(), no_marks_question(deck, found.as_deref(), &numbers, language))
            }
            (Gap::TablesLeft { deck, .. }, _) => {
                let tables = files
                    .iter()
                    .find(|file| file.name == *deck)
                    .and_then(|file| file.deck_facts.as_ref())
                    .map(super::deck_map::table_layouts)
                    .unwrap_or_default();
                let numbers = super::deck_map::numbers_of(flow_yaml);
                (deck.clone(), tables_left_question(deck, &tables, &numbers, language))
            }
            (Gap::NoneMatch { deck, marks, .. }, Language::Indonesian) => (
                deck.clone(),
                format!(
                    "Tanda di dek `{deck}` ({}) tidak sama dengan nilai yang diisi agent. Tanda mana yang harus \
                     diisi dengan apa?",
                    marks.join(" ")
                ),
            ),
            (Gap::NoneMatch { deck, marks, .. }, _) => (
                deck.clone(),
                format!(
                    "The marks in the deck `{deck}` ({}) do not match the values the agent fills. Which mark should \
                     get which value?",
                    marks.join(" ")
                ),
            ),
        };
        if !decks.contains(&deck) {
            decks.push(deck);
            asked.push(text);
        }
    }
    asked
}

/// The question for a deck whose map fills the narrative of each country and no table: which number
/// goes in which table. Only the tables are asked about; the app has placed the rest.
fn tables_left_question(deck: &str, tables: &[String], numbers: &[String], language: Language) -> String {
    let indonesian = language == Language::Indonesian;
    let list = tables.iter().take(6).cloned().collect::<Vec<_>>().join("; ");
    let available = match (numbers.is_empty(), indonesian) {
        (true, _) => String::new(),
        (false, true) => format!(" Angka yang tersedia: {}.", numbers.join("; ")),
        (false, false) => format!(" The numbers available: {}.", numbers.join("; ")),
    };
    if indonesian {
        format!(
            "Paragraf performa tiap negara di dek `{deck}` sudah diisi dari narasi, tetapi tabelnya belum punya angka: \
             {list}.{available} Angka mana yang masuk ke tabel yang mana?"
        )
    } else {
        format!(
            "The overall performance paragraph of each country in the deck `{deck}` is filled from the narrative, but its \
             tables have no numbers yet: {list}.{available} Which number goes in which table?"
        )
    }
}

/// The question for a deck with no marks and no map: what the deck has and which numbers there are,
/// so the answer can name which goes where (a template map is written from it).
fn no_marks_question(deck: &str, places: Option<&str>, numbers: &[String], language: Language) -> String {
    let indonesian = language == Language::Indonesian;
    let found = match (places, indonesian) {
        (Some(places), true) => format!(" Di dek saya menemukan: {places}."),
        (Some(places), false) => format!(" In the deck I found: {places}."),
        (None, _) => String::new(),
    };
    let available = match (numbers.is_empty(), indonesian) {
        (true, _) => String::new(),
        (false, true) => format!(" Angka yang tersedia: {}.", numbers.join("; ")),
        (false, false) => format!(" The numbers available: {}.", numbers.join("; ")),
    };
    if indonesian {
        format!(
            "Dek `{deck}` belum punya tanda {{{{...}}}} dan langkah isi dek belum punya template map, jadi dek hasilnya \
             akan sama dengan template.{found}{available} Angka mana yang masuk ke bagian dek yang mana?"
        )
    } else {
        format!(
            "The deck `{deck}` has no {{{{...}}}} marks and the deck step has no template map, so the filled deck \
             would come out the same as the template.{found}{available} Which number goes in which part of the deck?"
        )
    }
}

/// `flow_yaml` with each deck check the app wrote (`<fill step>_deck_check`) as it was in `before`, the
/// agent's document before a change. A model that rewrites the document for another reason
/// reworded the check too (retest 7), and the change then listed a step nobody asked to change.
pub(super) fn keep_guards(flow_yaml: String, before: Option<&str>) -> String {
    let Some(before) = before else { return flow_yaml };
    let (Ok(Json::Object(mut document)), Ok(old)) =
        (serde_saphyr::from_str::<Json>(&flow_yaml), serde_saphyr::from_str::<Json>(before))
    else {
        return flow_yaml;
    };
    let Some(old_nodes) = old.pointer("/graph/nodes").and_then(Json::as_array) else { return flow_yaml };
    let Some(nodes) = document.get_mut("graph").and_then(|graph| graph.get_mut("nodes")).and_then(Json::as_array_mut)
    else {
        return flow_yaml;
    };
    let is_guard = |node: &Json| {
        node.get("type").and_then(Json::as_str) == Some("rule-check")
            && node.get("id").and_then(Json::as_str).is_some_and(|id| id.ends_with("_deck_check"))
            && node.to_string().contains("deck_not_filled")
    };
    let mut restored = 0;
    for node in nodes.iter_mut().filter(|node| is_guard(node)) {
        let id = node.get("id").cloned();
        let Some(previous) =
            old_nodes.iter().find(|candidate| candidate.get("id") == id.as_ref() && is_guard(candidate))
        else {
            continue;
        };
        if previous != node {
            *node = previous.clone();
            restored += 1;
        }
    }
    if restored == 0 {
        return flow_yaml;
    }
    match serde_saphyr::to_string(&Json::Object(document)) {
        Ok(yaml) => {
            log::info!("{restored} deck check(s) the model reworded are as they were");
            yaml
        }
        Err(error) => {
            log::warn!("could not write the document back after keeping the deck checks: {error}");
            flow_yaml
        }
    }
}

/// `flow_yaml` with a `rule-check` after each fill step that has no template map over a deck known
/// to have no marks (a deck with another one can still be picked at a run): it stops the run when
/// the table cells of the result are all as the template has them. (A rule's message is a template: no braces in it.)
/// A step with a map is left alone: the plugin flags the slides, boxes and rows a map misses.
pub(super) fn add_deck_guard(flow_yaml: String, files: &[ExampleFileInfo], language: Language) -> String {
    if !crate::flow::has_rule_check_node() {
        return flow_yaml;
    }
    let Ok(Json::Object(mut document)) = serde_saphyr::from_str::<Json>(&flow_yaml) else { return flow_yaml };
    let Some(graph) = document.get_mut("graph").and_then(Json::as_object_mut) else { return flow_yaml };
    let mut nodes: Vec<Json> = graph.get("nodes").and_then(Json::as_array).cloned().unwrap_or_default();
    let mut edges: Vec<Json> = graph.get("edges").and_then(Json::as_array).cloned().unwrap_or_default();
    // Only a deck known to have no marks: with marks, the plugin flags a value that has no place.
    let fills: Vec<String> = nodes
        .iter()
        .filter(|node| is_fill(node) && !has_map(node))
        .filter(|node| {
            deck_of(node, &nodes, files).and_then(|deck| deck.deck_marks.as_ref()).is_some_and(Vec::is_empty)
        })
        .filter_map(|node| node.get("id").and_then(Json::as_str).map(str::to_owned))
        .collect();
    let edge_end = |edge: &Json, end: &str| edge.get(end).and_then(Json::as_str).map(str::to_owned);
    let mut added = 0;
    for fill in fills {
        let guard = format!("{fill}_deck_check");
        if nodes.iter().any(|node| node.get("id").and_then(Json::as_str) == Some(guard.as_str())) {
            continue;
        }
        // Another step already reads the result of the fill step for its table cells: it is guarded.
        if nodes.iter().any(|node| {
            node.get("type").and_then(Json::as_str) == Some("rule-check")
                && node.to_string().contains(&format!("\"{fill}\""))
                && node.to_string().contains("table_cells_changed")
        }) {
            continue;
        }
        let message = match language {
            Language::Indonesian => {
                "Dek tidak terisi: tidak ada sel tabel yang berbeda dari template, jadi angka baru tidak masuk. \
                 Tambahkan template map atau tanda di dek, lalu jalankan lagi."
            }
            _ => {
                "The deck was not filled: no table cell differs from the template, so the new numbers did not reach it. \
                 Add a template map or marks to the deck, then run again."
            }
        };
        let title = match language {
            Language::Indonesian => "Cek isi dek",
            _ => "Check the deck was filled",
        };
        nodes.push(json!({
            "id": guard,
            "type": "rule-check",
            "title": title,
            "values": { "deck": [fill, "data"] },
            "rules": [{
                "id": "deck_not_filled",
                "when": "deck.table_cells > 0 and deck.table_cells_changed == 0",
                "severity": "error",
                "message": message,
            }],
            // The deck is what the run is for: one that came out as the template is a failed run,
            // not a finished one with a flag nobody reads.
            "on_fail": "error",
        }));
        // The guard takes the place of the fill step in front of its followers.
        let followers: Vec<usize> = edges
            .iter()
            .enumerate()
            .filter(|(_, edge)| edge_end(edge, "source").as_deref() == Some(fill.as_str()))
            .map(|(index, _)| index)
            .collect();
        for index in followers {
            edges[index]["source"] = json!(guard);
        }
        edges.push(json!({ "source": fill, "target": guard }));
        // What the person reads after the run holds the guard's flags.
        for node in nodes.iter_mut().filter(|node| node.get("type").and_then(Json::as_str) == Some("end")) {
            if let Some(outputs) = node.get_mut("outputs").and_then(Json::as_array_mut) {
                outputs.push(
                    json!({ "variable": format!("{fill}_deck_check_flags"), "value_selector": [guard, "flags"] }),
                );
            }
        }
        added += 1;
    }
    if added == 0 {
        return flow_yaml;
    }
    graph.insert("nodes".into(), Json::Array(nodes));
    graph.insert("edges".into(), Json::Array(edges));
    match serde_saphyr::to_string(&Json::Object(document)) {
        Ok(yaml) => {
            log::info!("{added} deck step(s) now have a check that the deck was filled");
            yaml
        }
        Err(error) => {
            log::warn!("could not write the document back after adding the deck check: {error}");
            flow_yaml
        }
    }
}

#[cfg(test)]
mod tests;
