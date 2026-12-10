//! What a repair request shows the model besides the problem: the format guide's
//! sections for the node types the problem is about.
//!
//! graphrt's errors name the step and often only the serde complaint ("data did not
//! match any variant of untagged enum Repr", "missing field `value_selector`"). Measured
//! with gpt-4.1-mini, the model then guessed the shape again and often traded one error
//! for another (moving `value_selector` from the variables to the step and back) until
//! the repairs ran out. With the right section next to the problem it can copy the shape.

use serde_json::Value as Json;

use crate::flow::guide_sections;

/// Most sections one repair request carries, so a problem naming many steps stays short.
const MAX_SECTIONS: usize = 4;

/// Format guide sections for the problem: each node type it names (`` node `x` (end) ``,
/// or a step id found in `flow_yaml`), edges for an edge problem, and per-node options
/// for `on_error` / `retry`. Each section once, in the order the problem names them.
pub(super) fn format_help(problem: &str, flow_yaml: &str) -> Vec<String> {
    let node_types = node_types_by_id(flow_yaml);
    let mut sections: Vec<String> = Vec::new();
    let mut push = |section: Option<String>| {
        if let Some(section) = section {
            if !sections.contains(&section) && sections.len() < MAX_SECTIONS {
                sections.push(section);
            }
        }
    };
    for (name, kind_after) in backticked_names(problem) {
        let kind = kind_after.or_else(|| node_types.iter().find(|(id, _)| id == name).map(|(_, kind)| kind.as_str()));
        if let Some(kind) = kind {
            push(guide_sections::node_section(kind));
        }
    }
    let lowered = problem.to_lowercase();
    if lowered.contains("edge") || lowered.contains("handle") {
        push(guide_sections::edges_section());
    }
    if lowered.contains("on_error") || lowered.contains("strategy") || lowered.contains("retry") {
        push(guide_sections::options_section());
    }
    // "untagged enum Repr" says nothing a model can act on; name the selectors that cause it.
    if lowered.contains("untagged enum") || lowered.contains("invalid selector") {
        for (step, selector) in short_selectors(flow_yaml) {
            push(Some(format!(
                "Step `{step}` has the selector `{selector}`, which names no step: a selector is the step id, \
                 then its output, then keys below it, such as `[find, json, results]` or `[write, text]`. \
                 Use a step that exists, or leave the value out."
            )));
        }
    }
    sections
}

/// Most steps a repeated repair request shows, and most characters of each, so it stays short.
const MAX_SHOWN_STEPS: usize = 2;
const MAX_SHOWN_CHARS: usize = 1_800;

/// The steps of `flow_yaml` the problem names (`` node `fill_deck` ``), as they stand in the document, each in its own
/// fence: what a model that sent the same document twice needs to see to change the right lines. `None` when the
/// problem names no step of the document.
pub(super) fn named_steps(problem: &str, flow_yaml: &str) -> Option<String> {
    let document = serde_saphyr::from_str::<Json>(flow_yaml).ok()?;
    let nodes = document.pointer("/graph/nodes").and_then(Json::as_array)?;
    let mut shown: Vec<String> = Vec::new();
    for (name, _) in backticked_names(problem) {
        let Some(node) = nodes.iter().find(|node| node.get("id").and_then(Json::as_str) == Some(name)) else {
            continue;
        };
        let Ok(text) = serde_saphyr::to_string(node) else { continue };
        let text: String = text.chars().take(MAX_SHOWN_CHARS).collect();
        let block = format!("```yaml\n{}\n```", text.trim_end());
        if !shown.contains(&block) && shown.len() < MAX_SHOWN_STEPS {
            shown.push(block);
        }
    }
    (!shown.is_empty()).then(|| shown.join("\n\n"))
}

/// `(step id, selector)` for each selector of `flow_yaml` with fewer than two names.
fn short_selectors(flow_yaml: &str) -> Vec<(String, String)> {
    let Ok(document) = serde_saphyr::from_str::<Json>(flow_yaml) else { return Vec::new() };
    let Some(nodes) = document.pointer("/graph/nodes").and_then(Json::as_array) else { return Vec::new() };
    let mut found = Vec::new();
    for node in nodes {
        let Some(id) = node.get("id").and_then(Json::as_str) else { continue };
        collect_short_selectors(node, id, &mut found);
    }
    found
}

fn collect_short_selectors(value: &Json, step: &str, found: &mut Vec<(String, String)>) {
    match value {
        Json::Object(fields) => {
            for (key, field) in fields {
                let short = key.ends_with("selector") && field.as_array().is_some_and(|parts| parts.len() < 2);
                if short {
                    found.push((step.to_owned(), field.to_string()));
                } else {
                    collect_short_selectors(field, step, found);
                }
            }
        }
        Json::Array(items) => items.iter().for_each(|item| collect_short_selectors(item, step, found)),
        _ => {}
    }
}

/// Every `` `name` `` in `text`, with the word in parentheses right after it when there
/// is one (graphrt writes `` node `reply` (answer) ``).
fn backticked_names(text: &str) -> Vec<(&str, Option<&str>)> {
    let mut names = Vec::new();
    let mut parts = text.split('`');
    // Odd parts are inside backticks; the part after each one may start with " (kind)".
    let _ = parts.next();
    while let (Some(name), after) = (parts.next(), parts.next()) {
        let kind = after
            .and_then(|after| after.strip_prefix(" ("))
            .and_then(|rest| rest.split_once(')'))
            .map(|(kind, _)| kind)
            .filter(|kind| !kind.is_empty() && !kind.contains(' '));
        names.push((name, kind));
    }
    names
}

/// `(id, type)` of each node of the document, nested steps included; empty when it does not parse.
fn node_types_by_id(flow_yaml: &str) -> Vec<(String, String)> {
    let Ok(document) = serde_saphyr::from_str::<Json>(flow_yaml) else { return Vec::new() };
    let Some(nodes) = document.pointer("/graph/nodes").and_then(Json::as_array) else { return Vec::new() };
    nodes
        .iter()
        .filter_map(|node| Some((node.get("id")?.as_str()?.to_owned(), node.get("type")?.as_str()?.to_owned())))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    const DRAFT: &str =
        "graph:\n  nodes:\n    - { id: handoff, type: end }\n    - { id: tidy, type: template-transform }\n";

    #[test]
    fn the_steps_a_problem_names_are_shown_as_they_stand() {
        let shown = named_steps("workflow error: node `tidy` (template-transform): bad field `x`", DRAFT).unwrap();
        assert!(shown.starts_with("```yaml") && shown.contains("template-transform"), "{shown}");
        assert!(!shown.contains("handoff"), "only the step the problem names: {shown}");
        assert_eq!(named_steps("the numbers are wrong", DRAFT), None);
        assert_eq!(named_steps("node `nobody` failed", DRAFT), None, "a name that is no step of the document");
    }

    #[test]
    fn shows_the_section_of_the_node_type_graphrt_names() {
        let help = format_help("workflow error: node `handoff` (end): data did not match any variant", DRAFT);
        assert_eq!(help.len(), 1);
        assert!(help[0].starts_with("`end` - run outputs:"), "{}", help[0]);
        assert!(help[0].contains("value_selector"));
    }

    #[test]
    fn finds_the_type_of_a_step_named_without_one() {
        let help = format_help("workflow error: invalid node `tidy`: missing field `value_selector`", DRAFT);
        assert!(help[0].starts_with("`template-transform`"), "{help:?}");
        assert!(help[0].contains("variables: [{ variable: cafes, value_selector"), "{help:?}");
    }

    #[test]
    fn adds_edges_and_options_when_the_problem_is_about_them() {
        let help = format_help("invalid node `tidy`: unknown `on_error` strategy `fail-run`", DRAFT);
        assert!(help.iter().any(|section| section.starts_with("## Per-node options")), "{help:?}");
        let help = format_help("edge `a-b`: node `a` (llm) has no handle `yes`", DRAFT);
        assert!(help[0].starts_with("`llm`"), "{help:?}");
        assert!(help.iter().any(|section| section.starts_with("## Edges")), "{help:?}");
    }

    #[test]
    fn names_the_selector_behind_an_untagged_enum_complaint() {
        let draft = "graph:\n  nodes:\n    - id: end\n      type: end\n      outputs:\n        - { variable: phone, value_selector: [phone_number] }\n";
        let help = format_help(
            "workflow error: node `end` (end): data did not match any variant of untagged enum Repr",
            draft,
        );
        assert!(
            help.iter().any(|section| section.contains("Step `end` has the selector `[\"phone_number\"]`")),
            "{help:?}"
        );
    }

    #[test]
    fn says_nothing_extra_for_a_problem_it_cannot_place() {
        assert!(format_help("the reply did not contain a workflow document", "not yaml").is_empty());
    }

    #[test]
    fn every_node_type_of_the_guide_has_a_section() {
        for kind in [
            "start",
            "end",
            "answer",
            "llm",
            "agent",
            "tool",
            "question-classifier",
            "parameter-extractor",
            "http-request",
            "human-input",
            "if-else",
            "template-transform",
            "list-operator",
            "knowledge-retrieval",
            "variable-aggregator",
            "iteration",
            "loop",
        ] {
            let section = guide_sections::node_section(kind).unwrap_or_else(|| panic!("no section for {kind}"));
            assert!(!section.contains("\n`end` -") || kind == "end", "{kind} runs into the next section");
        }
        let human_input = guide_sections::node_section("human-input").unwrap();
        assert!(human_input.contains("on_expire: stop"), "{human_input}");
        assert!(!human_input.contains("if-else"), "{human_input}");
    }
}
