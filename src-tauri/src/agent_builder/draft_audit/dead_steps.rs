//! Steps that work out a value nothing reads.
//!
//! A retest asked for "the 2nd working day of each month". The builder cannot save that
//! schedule, and the model tried to model it with a step, `libur-nasional.count_working_days`,
//! whose answer no later step used (and whose end date was written as `-31`). A step that only
//! looks something up or counts it is there for its value: when no other step reads that
//! value, the step does nothing for the job and the person sees one more box to wonder about.
//! The check goes back to the model, which removes the step or uses its value.

use std::collections::BTreeSet;

use serde_json::Value as Json;

/// What a plugin step's name starts with when the step only reads or computes a value.
const VALUE_ONLY_PREFIXES: &[&str] = &["count_", "get_", "is_", "find_", "lookup_", "calculate_", "compute_", "list_"];

/// A message for the model when `flow_yaml` has a value-only plugin step that no step reads and
/// that `previous` (the document before a change) did not already have. `None` when there is none.
pub(crate) fn unused_result_problem(flow_yaml: &str, previous: Option<&str>) -> Option<String> {
    let before: BTreeSet<String> = previous.map(|document| value_only_steps(document).0).unwrap_or_default();
    let (candidates, read) = value_only_steps(flow_yaml);
    let dead: Vec<String> = candidates.into_iter().filter(|id| !read.contains(id) && !before.contains(id)).collect();
    if dead.is_empty() {
        return None;
    }
    let names = dead.iter().map(|id| format!("`{id}`")).collect::<Vec<_>>().join(", ");
    Some(format!(
        "step(s) {names} work out a value that no other step reads, so they do nothing for the job. Remove them, or \
         read their output in the step that needs it. If the job asks for something the steps cannot do (for example \
         a schedule on the 2nd working day, which is saved by the app and not by a step), do not add steps for it: \
         say so in your opening sentence"
    ))
}

/// The ids of the value-only plugin steps, and the ids every step's settings read.
fn value_only_steps(flow_yaml: &str) -> (BTreeSet<String>, BTreeSet<String>) {
    let Ok(document) = serde_saphyr::from_str::<Json>(flow_yaml) else { return Default::default() };
    let Some(nodes) = document.get("graph").and_then(|graph| graph.get("nodes")).and_then(Json::as_array) else {
        return Default::default();
    };
    let mut candidates = BTreeSet::new();
    let mut read = BTreeSet::new();
    for node in nodes {
        let id = node.get("id").and_then(Json::as_str).unwrap_or_default();
        let kind = node.get("type").and_then(Json::as_str).unwrap_or_default();
        if let Some((_, operation)) = kind.split_once('.') {
            if VALUE_ONLY_PREFIXES.iter().any(|prefix| operation.starts_with(prefix)) {
                candidates.insert(id.to_owned());
            }
        }
        let mut references = BTreeSet::new();
        collect_reads(node, &mut references);
        references.remove(id);
        read.extend(references);
    }
    (candidates, read)
}

/// Step ids read by the strings and `value_selector` lists inside `value`.
fn collect_reads(value: &Json, found: &mut BTreeSet<String>) {
    found.extend(selectors_read(value).into_iter().filter_map(|path| path.into_iter().next()));
}

/// Every `{{#step.output.key#}}` in the strings and every `value_selector` list (`[step, output, key]`)
/// inside `value`, as its parts.
pub(crate) fn selectors_read(value: &Json) -> Vec<Vec<String>> {
    let mut found = Vec::new();
    collect_selectors(value, &mut found);
    found
}

fn collect_selectors(value: &Json, found: &mut Vec<Vec<String>>) {
    match value {
        Json::String(text) => {
            let mut rest = text.as_str();
            while let Some(start) = rest.find("{{#") {
                let after = &rest[start + 3..];
                let end = after.find("#}}").unwrap_or(after.len());
                found.push(after[..end].split('.').map(|part| part.trim().to_owned()).collect());
                rest = &after[end.min(after.len())..];
            }
        }
        Json::Array(items) => {
            if items.len() >= 2 && items.iter().all(Json::is_string) {
                found.push(items.iter().filter_map(Json::as_str).map(str::to_owned).collect());
            }
            items.iter().for_each(|item| collect_selectors(item, found));
        }
        Json::Object(fields) => fields.values().for_each(|field| collect_selectors(field, found)),
        _ => {}
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const DEAD: &str = r#"
version: "1"
name: report
graph:
  nodes:
    - { id: start, type: start }
    - { id: schedule_day, type: libur-nasional.count_working_days, title: Find the day, start_date: "2026-12-01", end_date: "2026-12-31" }
    - { id: write, type: llm, title: Write, prompt: "Write the report." }
    - { id: end, type: end, outputs: [ { variable: text, value_selector: [write, text] } ] }
  edges:
    - { source: start, target: schedule_day }
    - { source: schedule_day, target: write }
    - { source: write, target: end }
"#;

    #[test]
    fn a_counting_step_nobody_reads_goes_back_to_the_model() {
        let problem = unused_result_problem(DEAD, None).unwrap();
        assert!(problem.contains("`schedule_day`") && problem.contains("2nd working day"), "{problem}");
    }

    #[test]
    fn a_step_whose_value_is_read_or_that_was_already_there_is_fine() {
        let read = DEAD.replace("Write the report.", "Report for day {{#schedule_day.data.count#}}.");
        assert_eq!(unused_result_problem(&read, None), None);
        assert_eq!(unused_result_problem(DEAD, Some(DEAD)), None, "the person's earlier agent is not sent back");
        let selector = DEAD.replace("[write, text]", "[schedule_day, data, count]");
        assert_eq!(unused_result_problem(&selector, None), None);
    }

    #[test]
    fn steps_that_act_are_never_flagged() {
        let sends = DEAD.replace("libur-nasional.count_working_days", "email.send_message");
        assert_eq!(unused_result_problem(&sends, None), None);
    }
}
