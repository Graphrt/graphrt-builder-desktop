//! One approval per item: a second question about what the person already approved goes back.
//!
//! Seen with gpt-5.4-mini in the outreach retest (2026-12-09): asked to send a file and a picture
//! with each message, it put a `human-input` before the message, another before the file and a
//! third before the picture, so the person answered three questions per business. The app's own
//! promise only needs one approval before anything is sent on a path ([`crate::flow`]), and the
//! prompt now says that one question covers a message and its files.
//!
//! This check finds a `human-input` that every path of its loop body (or of the top level)
//! reaches only through another `human-input`, with nothing new written in between (no `llm` or
//! `agent` step) and nothing the person can change in it (no form field): it shows nothing the
//! first question could not have shown. A question in a loop after one before the loop is not
//! one of these: it is asked per item. Waivable ([`super::waivers`]): a person may want it.

use std::collections::{BTreeMap, BTreeSet};

use serde_json::Value as Json;

const APPROVAL_KIND: &str = "human-input";
/// Steps that write something the person has not seen yet.
const WRITING_KINDS: &[&str] = &["llm", "agent"];

fn text<'a>(node: &'a Json, key: &str) -> &'a str {
    node.get(key).and_then(Json::as_str).unwrap_or_default()
}

fn has_fields(node: &Json) -> bool {
    node.pointer("/form/fields").and_then(Json::as_array).is_some_and(|fields| !fields.is_empty())
}

/// The approval every path to `step` passes, when nothing was written since: `None` when some
/// path reaches `step` from the entry of its scope without one, or passes a writing step first.
fn approval_before<'a>(
    step: &str,
    by_id: &BTreeMap<&'a str, &'a Json>,
    parents: &BTreeMap<&'a str, Vec<&'a str>>,
) -> Option<&'a str> {
    let scope = text(by_id.get(step)?, "parent");
    let mut found = None;
    let mut seen: BTreeSet<&str> = BTreeSet::new();
    let mut pending: Vec<&str> = parents.get(step).cloned().unwrap_or_default();
    if pending.is_empty() {
        return None;
    }
    while let Some(id) = pending.pop() {
        if !seen.insert(id) {
            continue;
        }
        let node = by_id.get(id)?;
        if text(node, "parent") != scope {
            return None;
        }
        let kind = text(node, "type");
        if kind == APPROVAL_KIND {
            found.get_or_insert(id);
            continue;
        }
        if WRITING_KINDS.contains(&kind) {
            return None;
        }
        let before = parents.get(id).filter(|sources| !sources.is_empty())?;
        pending.extend(before.iter().copied());
    }
    found
}

/// The problem to send back when a `human-input` asks again about what an earlier one of the same
/// item approved; `None` otherwise.
///
/// @example `approve_message -> send_message -> approve_file -> send_file` in one loop body is a
/// problem (`approve_file`); `approve_message` alone, or a second question after an `llm` step
/// wrote something new, is not.
pub(super) fn problem(flow_yaml: &str) -> Option<String> {
    let document: Json = serde_saphyr::from_str(flow_yaml).ok()?;
    let nodes = document.pointer("/graph/nodes")?.as_array()?;
    let edges = document.pointer("/graph/edges")?.as_array()?;
    let by_id: BTreeMap<&str, &Json> = nodes.iter().map(|node| (text(node, "id"), node)).collect();
    let mut parents: BTreeMap<&str, Vec<&str>> = BTreeMap::new();
    for edge in edges {
        parents.entry(text(edge, "target")).or_default().push(text(edge, "source"));
    }
    let repeated: Vec<String> = nodes
        .iter()
        .filter(|node| text(node, "type") == APPROVAL_KIND && !has_fields(node))
        .filter_map(|node| {
            let id = text(node, "id");
            approval_before(id, &by_id, &parents).map(|first| format!("step `{id}` asks again after `{first}`"))
        })
        .collect();
    if repeated.is_empty() {
        return None;
    }
    Some(format!(
        "{}: the person already approved this item there and nothing new was written since. One approval covers a \
         message and everything that goes with it. Remove the second `human-input`, connect the step before it \
         straight to the step its approving button led to, remove the steps only its other button led to, and name \
         what is sent (the text and each file) in the prompt of the first one. Keep a second question only when the \
         person asked for a separate one",
        repeated.join("; ")
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn flow(nodes: &str, edges: &str) -> String {
        format!("version: \"1\"\nname: t\ngraph:\n  nodes:\n{nodes}\n  edges:\n{edges}\n")
    }

    const LOOP_HEAD: &str = "    - { id: start, type: start }
    - { id: each, type: iteration, iterator_selector: [start, items] }
    - { id: each_start, type: iteration-start, parent: each }
    - { id: draft, type: llm, parent: each }
    - { id: approve_message, type: human-input, parent: each, prompt: Send? }
    - { id: send_message, type: whatsapp-web.send_message, parent: each }";

    const LOOP_EDGES: &str = "    - { source: start, target: each }
    - { source: each_start, target: draft }
    - { source: draft, target: approve_message }
    - { source: approve_message, target: send_message, handle: send }";

    #[test]
    fn a_question_before_each_attachment_of_an_approved_message_goes_back() {
        let nodes = format!(
            "{LOOP_HEAD}
    - {{ id: has_file, type: if-else, parent: each }}
    - {{ id: approve_file, type: human-input, parent: each, prompt: Send the file too? }}
    - {{ id: send_file, type: whatsapp-web.send_file, parent: each }}"
        );
        let edges = format!(
            "{LOOP_EDGES}
    - {{ source: send_message, target: has_file }}
    - {{ source: has_file, target: approve_file, handle: picked }}
    - {{ source: approve_file, target: send_file, handle: send }}"
        );
        let problem = problem(&flow(&nodes, &edges)).unwrap();
        assert!(problem.starts_with("step `approve_file` asks again after `approve_message`"), "{problem}");
        assert!(problem.contains("One approval covers a message and everything that goes with it"), "{problem}");
    }

    #[test]
    fn one_question_per_item_is_fine_also_after_a_question_before_the_loop() {
        let nodes = format!("{LOOP_HEAD}\n    - {{ id: confirm_search, type: human-input, prompt: Search? }}");
        let edges = "    - { source: start, target: confirm_search }
    - { source: confirm_search, target: each, handle: go }
    - { source: each_start, target: draft }
    - { source: draft, target: approve_message }
    - { source: approve_message, target: send_message, handle: send }";
        assert_eq!(problem(&flow(&nodes, edges)), None);
    }

    #[test]
    fn a_second_question_about_something_newly_written_or_to_be_changed_stays() {
        let written = format!(
            "{LOOP_HEAD}
    - {{ id: follow_up, type: llm, parent: each }}
    - {{ id: approve_follow_up, type: human-input, parent: each, prompt: And this? }}"
        );
        let edges = format!(
            "{LOOP_EDGES}
    - {{ source: send_message, target: follow_up }}
    - {{ source: follow_up, target: approve_follow_up }}"
        );
        assert_eq!(problem(&flow(&written, &edges)), None);

        let editable = format!(
            "{LOOP_HEAD}
    - {{ id: caption, type: human-input, parent: each, prompt: Caption?, form: {{ fields: [{{ name: caption, type: text }}] }} }}"
        );
        let edges = format!("{LOOP_EDGES}\n    - {{ source: send_message, target: caption }}");
        assert_eq!(problem(&flow(&editable, &edges)), None);
    }

    /// What gpt-5.4-mini made of "send a file and a picture too" (2026-12-09): three questions per business.
    #[test]
    fn the_document_with_three_questions_per_business_goes_back_for_the_two_after_the_first() {
        let problem = problem(include_str!("repeated_approval/fixtures/gpt-5-4-mini-three-approvals.yaml")).unwrap();
        assert!(problem.contains("step `approve_file` asks again after `approve_message`"), "{problem}");
        assert!(problem.contains("step `approve_image` asks again after"), "{problem}");
        assert_eq!(problem.matches("asks again after").count(), 2, "the first question stays: {problem}");
        assert_eq!(
            crate::agent_builder::waivers::waivable_in(&problem, &[]),
            [crate::agent_builder::waivers::REPEATED_APPROVAL]
        );
    }

    #[test]
    fn the_worked_example_and_the_reference_agent_ask_once_per_item() {
        for document in [
            include_str!("../../fixtures/flows/outreach_loop.yaml"),
            include_str!("../../fixtures/flows/maps_whatsapp_outreach.yaml"),
        ] {
            assert_eq!(problem(document), None);
        }
    }
}
