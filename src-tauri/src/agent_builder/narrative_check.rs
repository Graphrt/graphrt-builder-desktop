//! A narrative with nothing in it stops the run.
//!
//! The fourteenth round's p2 ran "successfully": the report step was told one number as its facts, answered that
//! the facts were missing, returned `items: []`, and the checks, which all ran before the model, had nothing to say.
//! The deck was saved with last month's texts. The app adds a `rule-check` right after a grounded model step
//! that writes a list of entries: no entry at all, or a summary too short to say anything, fails the run with the
//! reason, before a deck or a file is made from it. It reads the step's own output, no model and no data file.

use serde_json::{json, Value as Json};

/// Fewest characters a summary has when the step writes one.
const MIN_SUMMARY_CHARS: usize = 40;
pub(super) const STEP_SUFFIX: &str = "_not_empty";

fn id_of(node: &Json) -> &str {
    node.get("id").and_then(Json::as_str).unwrap_or_default()
}

/// The list of entries of a model step (`items`: an array of objects) and whether it writes a text `summary`.
fn entries_of(step: &Json) -> Option<(String, bool)> {
    let properties = step.pointer("/structured_output/schema/properties")?.as_object()?;
    let list = properties.iter().find_map(|(name, schema)| {
        (schema.get("type").and_then(Json::as_str) == Some("array")
            && schema.pointer("/items/type").and_then(Json::as_str) == Some("object"))
        .then(|| name.clone())
    })?;
    let summary =
        properties.get("summary").and_then(|schema| schema.get("type")).and_then(Json::as_str) == Some("string");
    Some((list, summary))
}

/// The key of the facts list an `attribution` names as entities (`[numbers, data, value, countries]`) and the key that
/// names each of them (`country`), for a narrative whose entries carry the deck's `code`: the lists the entries are to
/// cover, one entry for each.
fn entities_with_codes(step: &Json, list: &str) -> Option<(Vec<String>, String)> {
    step.pointer(&format!("/structured_output/schema/properties/{list}/items/properties/code"))?;
    let entity = step.pointer("/grounding/attribution/entities")?.as_array()?.first()?;
    let from: Vec<String> =
        entity.get("from")?.as_array()?.iter().filter_map(|part| part.as_str().map(str::to_owned)).collect();
    let label = entity.get("label")?.as_str()?.to_owned();
    (from.len() >= 3 && label.chars().all(|c| c.is_ascii_alphanumeric() || c == '_')).then_some((from, label))
}

/// `flow_yaml` with a `rule-check` after each grounded model step that writes a list of entries.
pub(super) fn add_not_empty_checks(flow_yaml: String) -> String {
    let Ok(Json::Object(mut document)) = serde_saphyr::from_str::<Json>(&flow_yaml) else { return flow_yaml };
    let Some(nodes) = document.get("graph").and_then(|graph| graph.get("nodes")).and_then(Json::as_array).cloned()
    else {
        return flow_yaml;
    };
    let mut added: Vec<(String, String)> = Vec::new();
    for step in nodes.iter().filter(|node| node.get("type").and_then(Json::as_str) == Some("llm")) {
        let id = id_of(step);
        let check = format!("{id}{STEP_SUFFIX}");
        if step.get("grounding").is_none() || nodes.iter().any(|node| id_of(node) == check) {
            continue;
        }
        let Some((list, summary)) = entries_of(step) else { continue };
        let mut rules = vec![json!({
            "id": "no_entries", "when": format!("narrative.{list} | length == 0"), "severity": "error",
            "message": "The report text has no entries: the model was not given the facts, or could not write from them. Nothing is saved.",
        })];
        if summary {
            rules.push(json!({
                "id": "summary_too_short", "when": format!("narrative.summary | length < {MIN_SUMMARY_CHARS}"), "severity": "error",
                "message": "The summary of the report text is empty or too short to say anything. Nothing is saved.",
            }));
        }
        let mut values = json!({ "narrative": [id, "structured_output"] });
        // Round 29: the text had entries for three of five markets, and the slides of the other two kept last month's
        // text. Each entity of the facts that the deck has a slide for is named when it has no entry.
        if let Some((from, label)) = entities_with_codes(step, &list) {
            values["entities"] = json!(from);
            rules.push(json!({
                "id": "entity_without_entry",
                "for_each": "entities",
                "when": format!("(item.{label} | string | upper) not in (narrative.{list} | selectattr('code') | map(attribute='code') | map('upper') | list)"),
                "severity": "warning",
                "section": format!("{{{{ item.{label} }}}}"),
                "message": "This market of the data has no entry in the report text, so its slide keeps last month's text. Run the agent again or write the entry.",
            }));
        }
        let node = json!({
            "id": check, "type": "rule-check", "title": "Make sure the report text is not empty",
            "values": values, "rules": rules, "on_fail": "error",
        });
        added.push((id.to_owned(), check));
        if let Some(list) =
            document.get_mut("graph").and_then(|graph| graph.get_mut("nodes")).and_then(Json::as_array_mut)
        {
            let at = list.iter().position(|candidate| id_of(candidate) == id).map_or(list.len(), |at| at + 1);
            list.insert(at, node);
        }
    }
    if added.is_empty() {
        return flow_yaml;
    }
    if let Some(edges) = document.get_mut("graph").and_then(|graph| graph.get_mut("edges")).and_then(Json::as_array_mut)
    {
        for (step, check) in &added {
            for edge in edges.iter_mut() {
                if edge.get("source").and_then(Json::as_str) == Some(step.as_str()) {
                    edge["source"] = json!(check);
                }
            }
            edges.push(json!({ "source": step, "target": check }));
        }
    }
    serde_saphyr::to_string(&Json::Object(document)).unwrap_or(flow_yaml)
}

/// `flow_yaml` with `revise: { max_rounds: 1 }` on each model step that writes structured output and has no `revise`.
///
/// The fifteenth measure's p2 ran its report steps to the end and failed at the first: the model's JSON had no
/// `summary` and the node stopped with "model output does not match the schema". graphrt asks the model again
/// with the issue when a `revise` block is set (an answer that is not JSON of the schema is one of its issues), but
/// a draft rarely has one. One round is the cost of one more call only when the answer is wrong. A step with a
/// grounding that is not a numbers check cannot have a `revise` and is left alone.
pub(super) fn add_schema_retry(flow_yaml: String) -> String {
    let Ok(Json::Object(mut document)) = serde_saphyr::from_str::<Json>(&flow_yaml) else { return flow_yaml };
    let Some(nodes) = document.get_mut("graph").and_then(|graph| graph.get_mut("nodes")).and_then(Json::as_array_mut)
    else {
        return flow_yaml;
    };
    let mut added = 0;
    for step in nodes.iter_mut().filter(|node| node.get("type").and_then(Json::as_str) == Some("llm")) {
        let structured = step.get("structured_output_enabled").and_then(Json::as_bool) == Some(true)
            && step.pointer("/structured_output/schema").is_some();
        let numbers_or_none = step.get("grounding").is_none_or(|grounding| {
            grounding.get("check").and_then(Json::as_str).is_none_or(|check| check == "numbers")
        });
        if structured && numbers_or_none && step.get("revise").is_none() {
            step["revise"] = json!({ "max_rounds": 1 });
            added += 1;
        }
    }
    if added == 0 {
        return flow_yaml;
    }
    serde_saphyr::to_string(&Json::Object(document)).unwrap_or(flow_yaml)
}

#[cfg(test)]
mod tests;
