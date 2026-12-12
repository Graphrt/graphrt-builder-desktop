//! A text with numbers that are not in its facts does not reach a step that sends it.
//!
//! The model step that writes a message from the facts can check every number it writes against them (`grounding`,
//! with `on_fail: output` by default: the answer comes out with `grounded: false` and the numbers it could not
//! place). Nothing read that. Item 375's uc03 sent "turun 16,85%" to the owner after its own check had flagged the
//! number twice, because the next step was the approval card and then the send. A grounded step whose text can reach a
//! step that sends or changes something outside the app gets a `rule-check` right after it that stops the run, with
//! the numbers it could not place, before the approval card or the send. It reads the step's own outputs: no model, no
//! data file.

use std::collections::{HashMap, HashSet};

use serde_json::{json, Value as Json};

/// The ending of the id of the check the app adds after a grounded step.
pub(super) const STEP_SUFFIX: &str = "_grounded";

fn id_of(node: &Json) -> &str {
    node.get("id").and_then(Json::as_str).unwrap_or_default()
}

/// Whether the model step checks its numbers and lets the answer out when it fails (`on_fail: error` already stops).
fn is_grounded_on_numbers(step: &Json) -> bool {
    let Some(grounding) = step.get("grounding") else { return false };
    grounding.get("check").and_then(Json::as_str).is_none_or(|check| check == "numbers")
        && grounding.get("on_fail").and_then(Json::as_str) != Some("error")
}

/// Plugins that work on this computer's own files: what they write is not sent to anyone.
const LOCAL_PLUGINS: &[&str] =
    &["excel-csv", "local-files", "pptx-template", "state-store", "duckdb", "ui-render", "text-compare"];

/// Whether the step sends or changes something outside the app and the agent's own files.
fn sends(node: &Json) -> bool {
    node.get("type").and_then(Json::as_str).is_some_and(|kind| {
        kind.split_once('.').is_some_and(|(plugin, _)| !LOCAL_PLUGINS.contains(&plugin))
            && crate::plugins::operations::sends(kind)
    })
}

/// The ids of the steps that can run after `from`, following the edges.
fn reachable_from(from: &str, edges: &[Json]) -> HashSet<String> {
    let mut next: HashMap<&str, Vec<&str>> = HashMap::new();
    for edge in edges {
        if let (Some(source), Some(target)) =
            (edge.get("source").and_then(Json::as_str), edge.get("target").and_then(Json::as_str))
        {
            next.entry(source).or_default().push(target);
        }
    }
    let mut seen: HashSet<String> = HashSet::new();
    let mut open = vec![from];
    while let Some(id) = open.pop() {
        for target in next.get(id).into_iter().flatten() {
            if seen.insert((*target).to_owned()) {
                open.push(target);
            }
        }
    }
    seen
}

/// `flow_yaml` with a `rule-check` after each grounded model step whose text can reach a sending step.
pub(super) fn add_gates(flow_yaml: String) -> String {
    let Ok(Json::Object(mut document)) = serde_saphyr::from_str::<Json>(&flow_yaml) else { return flow_yaml };
    let Some(graph) = document.get("graph").and_then(Json::as_object) else { return flow_yaml };
    let (Some(nodes), Some(edges)) =
        (graph.get("nodes").and_then(Json::as_array).cloned(), graph.get("edges").and_then(Json::as_array).cloned())
    else {
        return flow_yaml;
    };
    let mut added: Vec<(String, String)> = Vec::new();
    for step in nodes.iter().filter(|node| node.get("type").and_then(Json::as_str) == Some("llm")) {
        let id = id_of(step);
        let check = format!("{id}{STEP_SUFFIX}");
        if !is_grounded_on_numbers(step) || nodes.iter().any(|node| id_of(node) == check) {
            continue;
        }
        let after = reachable_from(id, &edges);
        if !nodes.iter().any(|node| after.contains(id_of(node)) && sends(node)) {
            continue;
        }
        let node = json!({
            "id": check, "type": "rule-check", "title": "Make sure every number of the text is in the facts",
            "values": { "grounded": [id, "grounded"], "unsupported": [id, "unsupported"] },
            "rules": [{
                "id": "numbers_not_in_the_facts", "when": "grounded == false", "severity": "error",
                "message": "The text has numbers that are not in the facts ({{ unsupported | map(attribute='number') | join(', ') }}). Nothing is sent: run the agent again, or check the data.",
            }],
            "on_fail": "error",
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
mod tests {
    use super::*;

    /// uc03's agent at the end of the round: the grounded step, the approval card, the email and the Slack post.
    const UC03: &str = include_str!("brief_check/fixtures/item375-uc03-flow.yaml");

    fn edges_of(flow_yaml: &str) -> Vec<(String, String)> {
        let document: Json = serde_saphyr::from_str(flow_yaml).unwrap();
        document
            .pointer("/graph/edges")
            .and_then(Json::as_array)
            .unwrap()
            .iter()
            .map(|edge| (edge["source"].as_str().unwrap().to_owned(), edge["target"].as_str().unwrap().to_owned()))
            .collect()
    }

    #[test]
    fn a_text_that_can_reach_a_send_is_stopped_when_its_numbers_are_not_in_the_facts() {
        let gated = add_gates(UC03.to_owned());
        let edges = edges_of(&gated);
        let writer = "susun_pesan_rekap";
        assert!(gated.contains("susun_pesan_rekap_grounded") && gated.contains("grounded == false"), "{gated}");
        assert!(edges.contains(&(writer.into(), "susun_pesan_rekap_grounded".into())), "{edges:?}");
        assert!(edges.contains(&("susun_pesan_rekap_grounded".into(), "persetujuan_kirim".into())), "{edges:?}");
        assert!(!edges.contains(&(writer.into(), "persetujuan_kirim".into())), "{edges:?}");
        assert_eq!(crate::agent_builder::rule_expressions::unknown_call_problem(&gated), None);
        assert_eq!(add_gates(gated.clone()), gated, "added once");
    }

    /// The gate is a document graphrt reads: a grounded step, the gate it gets and the end.
    #[test]
    fn the_gate_is_a_step_graphrt_reads() {
        let flow = "version: \"1\"\nname: gate\ngraph:\n  nodes:\n    - { id: start, type: start }\n    - { id: write, type: llm, title: Write, model: { provider: openai, name: gpt-4o-mini }, prompt_template: [ { role: user, text: hi } ], grounding: { facts: [[start, x]], check: numbers, on_fail: output } }\n    - { id: end, type: end, outputs: [ { variable: text, value_selector: [write, text] } ] }\n  edges:\n    - { source: start, target: write }\n    - { source: write, target: end }\n";
        crate::flow::compile_draft(flow).expect("the plain document compiles");
        // Nothing after it sends, so the gate is not added; the rule itself is read when it is.
        assert_eq!(add_gates(flow.to_owned()), flow);
        let rule = json!({ "id": "r", "type": "rule-check", "values": { "grounded": ["write", "grounded"], "unsupported": ["write", "unsupported"] },
            "rules": [{ "id": "numbers_not_in_the_facts", "when": "grounded == false", "severity": "error", "message": "x {{ unsupported | map(attribute='number') | join(', ') }}" }], "on_fail": "error" });
        let with_rule = flow.replace("    - { id: end,", &format!("    - {}\n    - {{ id: end,", rule)).replace(
            "{ source: write, target: end }",
            "{ source: write, target: r }\n    - { source: r, target: end }",
        );
        crate::flow::compile_draft(&with_rule).expect("a rule-check with the gate's rule compiles");
    }

    #[test]
    fn a_text_that_reaches_no_send_or_stops_by_itself_gets_no_gate() {
        // No step sends: the person reads the text in the run.
        let no_send = UC03.replace("email.send_email", "duckdb.query").replace("slack.api_request", "duckdb.query");
        assert_eq!(add_gates(no_send.clone()), no_send);
        // The step already stops the run.
        let stops = UC03.replace("on_fail: output", "on_fail: error");
        assert_eq!(add_gates(stops.clone()), stops);
        assert_eq!(add_gates("not a document".to_owned()), "not a document");
    }
}
