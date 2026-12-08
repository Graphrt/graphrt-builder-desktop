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
        let node = json!({
            "id": check, "type": "rule-check", "title": "Make sure the report text is not empty",
            "values": { "narrative": [id, "structured_output"] }, "rules": rules, "on_fail": "error",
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

#[cfg(test)]
mod tests;
