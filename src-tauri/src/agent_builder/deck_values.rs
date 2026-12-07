//! The values of a deck step that has no place in the deck are the narrative's `items`.
//!
//! A deck with no `{{marks}}` is filled through a template map, and the map the app writes
//! ([`super::deck_narrative_map`]) reads one value: the `items` of the narrative step. In the eighth
//! retest a small model gave such a deck three values of its own (`Month`, `Insight`, `Narrative`),
//! marks the deck has never had. The plugin fills what a mark or a map points at and ignores the
//! rest, so nothing was filled, the app's map was not written (it looks for `items`) and the run
//! stopped at the deck check. When the narrative step already writes `items` (an entry with a
//! `title` for each country), the values of the step become that one value and the app's map follows.

use serde_json::{json, Value as Json};

use super::deck_narrative_map::family_of;
use super::deck_places::deck_of;
use super::file_structure::ExampleFileInfo;

const FILL: &str = "pptx-template.fill";

/// The model step whose structured output has an `items` list of entries with a `title`.
fn writes_items(node: &Json) -> bool {
    node.get("type").and_then(Json::as_str) == Some("llm")
        && node.pointer("/structured_output/schema/properties/items/items/properties/title").is_some()
}

/// The narrative step a fill step reads: the one its values name, else the only one that writes items.
fn narrative_of(step: &Json, nodes: &[Json]) -> Option<String> {
    let values = step.get("values").and_then(Json::as_object);
    let named = values.into_iter().flat_map(|values| values.values()).filter_map(Json::as_str).find_map(|value| {
        let reference = value.trim().strip_prefix("{{#")?.strip_suffix("#}}")?;
        let id = reference.split('.').next()?;
        nodes
            .iter()
            .any(|node| writes_items(node) && node.get("id").and_then(Json::as_str) == Some(id))
            .then(|| id.to_owned())
    });
    named.or_else(|| {
        let mut writers = nodes.iter().filter(|node| writes_items(node)).filter_map(|node| node.get("id")?.as_str());
        let only = writers.next()?;
        writers.next().is_none().then(|| only.to_owned())
    })
}

/// `flow_yaml` with the values of each fill step over a deck that has no marks, no map and a slide
/// per country replaced by the `items` of the narrative step, when that step writes them. Returned
/// as it is when no step needs it.
pub(super) fn point_values_at_the_narrative(flow_yaml: String, files: &[ExampleFileInfo]) -> String {
    let Ok(Json::Object(mut document)) = serde_saphyr::from_str::<Json>(&flow_yaml) else { return flow_yaml };
    let Some(nodes) = document.get_mut("graph").and_then(|graph| graph.get_mut("nodes")).and_then(Json::as_array_mut)
    else {
        return flow_yaml;
    };
    let mut plans: Vec<(String, String)> = Vec::new();
    for step in nodes.iter().filter(|node| node.get("type").and_then(Json::as_str) == Some(FILL)) {
        let has_map = step.get("map").is_some_and(|map| !map.is_null() && map.as_str() != Some(""));
        let Some(id) = step.get("id").and_then(Json::as_str) else { continue };
        if has_map {
            continue;
        }
        let Some(deck) = deck_of(step, nodes, files) else { continue };
        if !deck.deck_marks.as_ref().is_some_and(Vec::is_empty) {
            continue;
        }
        if deck.deck_facts.as_ref().and_then(family_of).is_none() {
            continue;
        }
        let reads_items = step.get("values").and_then(Json::as_object).is_some_and(|values| {
            values.values().filter_map(Json::as_str).any(|value| value.contains(".structured_output.items#}}"))
        });
        if reads_items {
            continue;
        }
        let Some(narrative) = narrative_of(step, nodes) else { continue };
        plans.push((id.to_owned(), narrative));
    }
    if plans.is_empty() {
        return flow_yaml;
    }
    for (id, narrative) in &plans {
        if let Some(step) = nodes.iter_mut().find(|node| node.get("id").and_then(Json::as_str) == Some(id.as_str())) {
            step["values"] = json!({ "items": format!("{{{{#{narrative}.structured_output.items#}}}}") });
        }
    }
    match serde_saphyr::to_string(&Json::Object(document)) {
        Ok(yaml) => {
            log::info!("{} deck step(s) now read the items of the narrative: the deck has no marks", plans.len());
            yaml
        }
        Err(error) => {
            log::warn!("could not write the document back after pointing the deck values at the narrative: {error}");
            flow_yaml
        }
    }
}
