//! Slips of a draft's structure the app mends itself: a step written inside a loop without
//! saying so is put into the loop, and parts of the reply written into the document are taken out.
//!
//! Every step of a loop's body names the loop as its `parent`. Models forget it on the steps a
//! change adds: the owner's outreach agent failed its first test run with "edge
//! `draft_message-show_message-1` crosses scopes", and gpt-5.4-mini spent three repair rounds on
//! "edge `promo_file_exists-send_promo_file-8` crosses scopes" and gave up, so "send the file
//! too" was never built. The edges already say where such a step belongs: every step it is
//! connected to is in the same body.
//!
//! Steps with no `parent` that are connected to each other form a group. When everything else
//! the group is connected to is in one loop body, the group gets that loop as its `parent`. A
//! group with a neighbour outside the body is left alone: that is a real mistake of the edges,
//! and the compile error says so.

use std::collections::{BTreeMap, BTreeSet};

use serde_json::Value as Json;

/// `flow_yaml` with each parentless step that is only connected to one loop's body given that
/// loop as its `parent`; returned as it is when nothing applies or it cannot be read.
///
/// @example `send_file` (no parent) with edges `approve -> send_file -> mark_sent`, where both
/// neighbours have `parent: each_place`, gets `parent: each_place`.
pub(super) fn adopt_into_loops(flow_yaml: String) -> String {
    let Ok(Json::Object(mut document)) = serde_saphyr::from_str::<Json>(&flow_yaml) else { return flow_yaml };
    let Some(graph) = document.get_mut("graph").and_then(Json::as_object_mut) else { return flow_yaml };
    let edges: Vec<(String, String)> = graph
        .get("edges")
        .and_then(Json::as_array)
        .into_iter()
        .flatten()
        .filter_map(|edge| Some((edge.get("source")?.as_str()?.to_owned(), edge.get("target")?.as_str()?.to_owned())))
        .collect();
    let Some(nodes) = graph.get_mut("nodes").and_then(Json::as_array_mut) else { return flow_yaml };
    let parents: BTreeMap<String, Option<String>> = nodes
        .iter()
        .filter_map(|node| {
            let id = node.get("id")?.as_str()?.to_owned();
            Some((id, node.get("parent").and_then(Json::as_str).map(str::to_owned)))
        })
        .collect();
    let kinds: BTreeMap<String, String> = nodes
        .iter()
        .filter_map(|node| Some((node.get("id")?.as_str()?.to_owned(), node.get("type")?.as_str()?.to_owned())))
        .collect();
    // The steps that could be forgotten ones: no `parent`, and not a step that is never in a body.
    let is_free = |id: &String| {
        parents.get(id).is_some_and(Option::is_none)
            && !matches!(kinds.get(id).map(String::as_str).unwrap_or_default(), "start" | "end" | "iteration" | "loop")
    };
    let neighbours_of = |id: &String| -> Vec<&String> {
        edges
            .iter()
            .filter_map(|(source, target)| match (source == id, target == id) {
                (true, false) => Some(target),
                (false, true) => Some(source),
                _ => None,
            })
            .collect()
    };
    // A chain of new steps is one group: the steps without a parent that are connected to each other.
    let mut adopted: BTreeMap<String, String> = BTreeMap::new();
    let mut seen: BTreeSet<String> = BTreeSet::new();
    let free: Vec<String> = parents.keys().filter(|id| is_free(id)).cloned().collect();
    for first in &free {
        if seen.contains(first) {
            continue;
        }
        let mut group: Vec<String> = Vec::new();
        let mut outside: Vec<&String> = Vec::new();
        let mut queue = vec![first.clone()];
        while let Some(id) = queue.pop() {
            if !seen.insert(id.clone()) {
                continue;
            }
            for neighbour in neighbours_of(&id) {
                if is_free(neighbour) {
                    queue.push(neighbour.clone());
                } else {
                    outside.push(neighbour);
                }
            }
            group.push(id);
        }
        // Everything the group touches is in one body: the group belongs to it.
        let bodies: BTreeSet<Option<&String>> =
            outside.iter().map(|neighbour| parents.get(*neighbour).and_then(Option::as_ref)).collect();
        if let [Some(body)] = bodies.into_iter().collect::<Vec<_>>().as_slice() {
            for id in group {
                adopted.insert(id, (*body).clone());
            }
        }
    }
    if adopted.is_empty() {
        return flow_yaml;
    }
    for node in nodes.iter_mut() {
        let Some(body) = node.get("id").and_then(Json::as_str).and_then(|id| adopted.get(id)) else { continue };
        if let Some(fields) = node.as_object_mut() {
            fields.insert("parent".to_owned(), Json::String(body.clone()));
        }
    }
    match serde_saphyr::to_string(&Json::Object(document)) {
        Ok(yaml) => {
            log::info!("{} step(s) written inside a loop without `parent` were put into it", adopted.len());
            yaml
        }
        Err(_) => flow_yaml,
    }
}

/// Parts of the reply a model sometimes writes inside the document: they belong after the fence.
const REPLY_PARTS: &[&str] = &["Brief", "brief", "Questions", "questions", "Agent name"];

/// `flow_yaml` without the parts of the reply written into it as top-level keys (`Brief:` with
/// its lines, inside the YAML fence): graphrt refuses the unknown field and a repair round went
/// on telling the model so. The brief itself is still read from the reply's text. Returned as it
/// is when it has none or cannot be read.
pub(super) fn drop_reply_parts(flow_yaml: String) -> String {
    if !REPLY_PARTS.iter().any(|part| flow_yaml.contains(&format!("\n{part}:"))) {
        return flow_yaml;
    }
    let Ok(Json::Object(mut document)) = serde_saphyr::from_str::<Json>(&flow_yaml) else { return flow_yaml };
    let before = document.len();
    document.retain(|key, _| !REPLY_PARTS.contains(&key.as_str()));
    if document.len() == before {
        return flow_yaml;
    }
    serde_saphyr::to_string(&Json::Object(document)).unwrap_or(flow_yaml)
}

#[cfg(test)]
mod tests {
    use super::*;

    const OUTREACH: &str = include_str!("../../fixtures/flows/outreach_loop.yaml");

    fn parent_of(flow_yaml: &str, id: &str) -> Option<String> {
        let document: Json = serde_saphyr::from_str(flow_yaml).unwrap();
        document["graph"]["nodes"]
            .as_array()
            .unwrap()
            .iter()
            .find(|node| node["id"] == id)
            .and_then(|node| node.get("parent").and_then(Json::as_str).map(str::to_owned))
    }

    /// The retest's change: two steps added after the send, neither with a `parent`.
    #[test]
    fn steps_added_inside_a_loop_without_a_parent_are_put_into_it_and_the_flow_compiles() {
        let forgotten = OUTREACH
            .replace(
                "      title: Note that it was sent\n      parent: each_cafe\n",
                "      title: Note that it was sent\n",
            )
            .replace(
                "      title: Send the WhatsApp message\n      parent: each_cafe\n",
                "      title: Send the WhatsApp message\n",
            );
        assert_ne!(forgotten, OUTREACH);
        assert!(crate::flow::summarize_flow(&forgotten).is_err(), "edges cross scopes as written");

        let mended = adopt_into_loops(forgotten);

        assert_eq!(parent_of(&mended, "send_message").as_deref(), Some("each_cafe"));
        assert_eq!(parent_of(&mended, "mark_sent").as_deref(), Some("each_cafe"));
        crate::flow::summarize_flow(&mended).expect("the mended document compiles");
    }

    /// gpt-5.4-mini wrote its `Brief:` lines inside the fence; "unknown field `Brief`" cost a round.
    #[test]
    fn the_brief_written_inside_the_document_is_taken_out_of_it() {
        let with_brief = format!("{OUTREACH}Brief:\n  - amount: at most 20\n  - channel: whatsapp-web\n");
        assert!(crate::flow::summarize_flow(&with_brief).is_err());
        let mended = drop_reply_parts(with_brief);
        assert!(!mended.contains("Brief"), "{mended}");
        crate::flow::summarize_flow(&mended).expect("the document compiles without it");
        assert_eq!(drop_reply_parts(OUTREACH.to_owned()), OUTREACH);
    }

    #[test]
    fn a_document_that_is_right_and_a_step_between_two_scopes_are_left_alone() {
        assert_eq!(adopt_into_loops(OUTREACH.to_owned()), OUTREACH);
        // `count_results` follows the loop itself: it is outside, and stays there.
        assert_eq!(parent_of(OUTREACH, "count_results"), None);
        // A step tied to the body and to a step outside it is a real mistake, not a forgotten parent.
        let torn = OUTREACH
            .replace(
                "      title: Note that it was sent\n      parent: each_cafe\n",
                "      title: Note that it was sent\n",
            )
            .replace(
                "    - { source: count_results, target: end }",
                "    - { source: count_results, target: end }\n    - { source: mark_sent, target: count_results }",
            );
        let unchanged = adopt_into_loops(torn.clone());
        assert_eq!(parent_of(&unchanged, "mark_sent"), None);
        assert_eq!(unchanged, torn);
    }
}
