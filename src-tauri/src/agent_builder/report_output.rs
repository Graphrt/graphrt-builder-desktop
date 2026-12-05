//! What a report's run result holds.
//!
//! The run-outputs guide names two counters as examples (`messages_sent`, `places_found`), and a
//! fifth retest's report agent, which sends nothing and looks nothing up, came back with both
//! (always 0 and 7) next to its `summary`: counters of a different job. A report counts what it
//! covers (`countries_found`), so the two example names are dropped from a draft whose steps only
//! read the person's files and fill a deck.

use serde_json::Value as Json;

/// Counters of the guide's example (an outreach job), meaningless in a report.
const EXAMPLE_COUNTERS: &[&str] = &["messages_sent", "places_found"];

/// Plugins whose steps only read, compute and fill files on this computer.
const LOCAL_PLUGINS: &[&str] = &["duckdb", "excel-csv", "pptx-template", "local-files"];

/// Step kinds of the document itself, with no outside effect.
const PLAIN_KINDS: &[&str] = &[
    "start",
    "end",
    "llm",
    "text-check",
    "rule-check",
    "human-input",
    "if-else",
    "iteration",
    "template-transform",
    "variable-aggregator",
];

/// Whether every step reads, computes or fills the person's files, and the draft has such a step
/// (a report), so a counter of messages or places has nothing to count.
fn is_local_report(nodes: &[Json]) -> bool {
    let kinds: Vec<&str> = nodes.iter().filter_map(|node| node.get("type").and_then(Json::as_str)).collect();
    let local = |kind: &str| kind.split_once('.').is_some_and(|(plugin, _)| LOCAL_PLUGINS.contains(&plugin));
    kinds.iter().any(|kind| local(kind)) && kinds.iter().all(|kind| PLAIN_KINDS.contains(kind) || local(kind))
}

/// `flow_yaml` without the example counters of a local report: their fields in the model step's
/// schema and the `end` outputs that read them. A draft that does something else is left alone.
pub(super) fn drop_example_counters(flow_yaml: String) -> String {
    let Ok(Json::Object(mut document)) = serde_saphyr::from_str::<Json>(&flow_yaml) else { return flow_yaml };
    let Some(nodes) = document.get_mut("graph").and_then(|graph| graph.get_mut("nodes")).and_then(Json::as_array_mut)
    else {
        return flow_yaml;
    };
    if !is_local_report(nodes) {
        return flow_yaml;
    }
    let mut removed = 0;
    for node in nodes.iter_mut() {
        match node.get("type").and_then(Json::as_str) {
            Some("llm") => {
                if let Some(schema) = node.pointer_mut("/structured_output/schema") {
                    if let Some(properties) = schema.get_mut("properties").and_then(Json::as_object_mut) {
                        for name in EXAMPLE_COUNTERS {
                            removed += usize::from(properties.remove(*name).is_some());
                        }
                    }
                    if let Some(required) = schema.get_mut("required").and_then(Json::as_array_mut) {
                        required.retain(|name| !name.as_str().is_some_and(|name| EXAMPLE_COUNTERS.contains(&name)));
                    }
                }
            }
            Some("end") => {
                if let Some(outputs) = node.get_mut("outputs").and_then(Json::as_array_mut) {
                    let before = outputs.len();
                    outputs.retain(|output| {
                        let variable = output.get("variable").and_then(Json::as_str).unwrap_or_default();
                        let field =
                            output.pointer("/value_selector").and_then(Json::as_array).and_then(|path| path.last());
                        !EXAMPLE_COUNTERS.contains(&variable)
                            && !field.and_then(Json::as_str).is_some_and(|field| EXAMPLE_COUNTERS.contains(&field))
                    });
                    removed += before - outputs.len();
                }
            }
            _ => {}
        }
    }
    if removed == 0 {
        return flow_yaml;
    }
    match serde_saphyr::to_string(&Json::Object(document)) {
        Ok(yaml) => {
            log::info!("dropped {removed} counter(s) of the guide's example from a report");
            yaml
        }
        Err(error) => {
            log::warn!("could not write the document back after dropping example counters: {error}");
            flow_yaml
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The final draft of the fifth retest (p2): a report with `messages_sent` and `places_found`.
    const P2: &str = include_str!("eval5_fixtures/p2-eval5.yaml");

    #[test]
    fn a_report_loses_the_counters_of_the_guides_example() {
        let mended = drop_example_counters(P2.to_owned());
        assert!(!mended.contains("messages_sent") && !mended.contains("places_found"), "{mended}");
        // What the report counts stays, in the schema, its required list and the outputs.
        assert!(mended.contains("countries_found"), "{mended}");
        assert_eq!(mended.matches("countries_found").count(), P2.matches("countries_found").count());
        assert!(mended.contains("variable: deck"), "{mended}");
    }

    #[test]
    fn a_second_round_changes_nothing() {
        let once = drop_example_counters(P2.to_owned());
        assert_eq!(drop_example_counters(once.clone()), once);
    }

    #[test]
    fn a_job_that_sends_or_looks_things_up_keeps_its_counters() {
        let outreach = P2.replace("type: pptx-template.fill", "type: whatsapp.send");
        assert_eq!(drop_example_counters(outreach.clone()), outreach);
        let http = P2.replace("type: human-input", "type: http-request");
        assert_eq!(drop_example_counters(http.clone()), http);
    }

    #[test]
    fn a_draft_without_a_file_step_is_not_a_report() {
        let flow = "graph:\n  nodes:\n    - { id: start, type: start }\n    - { id: end, type: end, outputs: [{ variable: messages_sent, value_selector: [w, structured_output, messages_sent] }] }\n";
        assert_eq!(drop_example_counters(flow.to_owned()), flow);
    }
}
