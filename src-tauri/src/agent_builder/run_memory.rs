//! What an agent remembers between runs must be written as well as read, and read as a list.
//!
//! Seen with gpt-5.4-mini in the outreach retest (2026-12-10): asked to leave out the numbers
//! messaged in earlier runs, it added `state-store.filter_unseen` with `mark: false` and no
//! `state-store.mark_seen` anywhere, so every run found every number new; and it read the ids
//! from `{{#with_phone.result.phones#}}`, a field a list does not have, so the step got nothing.
//!
//! Two checks of a document that uses the `state-store` plugin, both sent back with what to write:
//! - [`never_marked`]: a `filter_unseen` that only reads (`mark: false`) in a namespace no
//!   `mark_seen` step writes to;
//! - [`ids_from_a_list_field`]: `ids` read from a field below the list a `list-operator` gives.
//!
//! Waivable ([`super::waivers`]): new and narrow, they must not be able to end a build.

use serde_json::Value as Json;

const FILTER: &str = "state-store.filter_unseen";
const MARK: &str = "state-store.mark_seen";
/// Steps whose `ids` say which items are meant.
const ID_STEPS: &[&str] = &[FILTER, MARK, "state-store.forget_seen"];

fn nodes_of(flow_yaml: &str) -> Option<Vec<Json>> {
    let document: Json = serde_saphyr::from_str(flow_yaml).ok()?;
    Some(document.pointer("/graph/nodes")?.as_array()?.clone())
}

fn text<'a>(node: &'a Json, key: &str) -> &'a str {
    node.get(key).and_then(Json::as_str).unwrap_or_default()
}

/// `mark: false`, written as a boolean or as text.
fn only_reads(node: &Json) -> bool {
    match node.get("mark") {
        Some(Json::Bool(mark)) => !mark,
        Some(Json::String(mark)) => mark.trim().eq_ignore_ascii_case("false"),
        _ => false,
    }
}

/// The problem to send back when a `filter_unseen` step only reads and no `mark_seen` step of
/// the document writes to its namespace; `None` otherwise.
///
/// @example `filter_unseen` with `mark: false` in `offers-sent` and no `mark_seen` is a problem;
/// with a `mark_seen` in `offers-sent`, or with `mark` left at its default, it is not.
pub(super) fn never_marked(flow_yaml: &str) -> Option<String> {
    let nodes = nodes_of(flow_yaml)?;
    let marked: Vec<&str> =
        nodes.iter().filter(|node| text(node, "type") == MARK).map(|node| text(node, "namespace")).collect();
    let unmarked: Vec<String> = nodes
        .iter()
        .filter(|node| text(node, "type") == FILTER && only_reads(node))
        .filter(|node| !marked.contains(&text(node, "namespace")))
        .map(|node| format!("step `{}` (namespace `{}`)", text(node, "id"), text(node, "namespace")))
        .collect();
    if unmarked.is_empty() {
        return None;
    }
    Some(format!(
        "{} only reads which ids are new (`mark: false`) and no `{MARK}` step writes to that namespace, so nothing \
         is ever remembered and the next run finds every item new again. Add a `{MARK}` step with the same \
         `namespace` right after the step that handles an item (inside the loop, after the send succeeded), with \
         `ids: [\"{{{{#<loop>.item.<id field>#}}}}\"]`",
        unmarked.join("; ")
    ))
}

/// The `list-operator` step and the field a value reads below its list: `{{#with_phone.result.phones#}}`
/// names (`with_phone`, `phones`). `None` for a read of the list itself or of one item by its index.
fn list_field_read<'a>(value: &'a str, nodes: &[Json]) -> Option<(&'a str, &'a str)> {
    let inner = value.trim().strip_prefix("{{#")?.strip_suffix("#}}")?;
    let mut parts = inner.split('.');
    let (step, output, field) = (parts.next()?, parts.next()?, parts.next()?);
    let is_list = nodes.iter().any(|node| text(node, "id") == step && text(node, "type") == "list-operator");
    (is_list && output == "result" && field.parse::<usize>().is_err()).then_some((step, field))
}

/// The problem to send back when the `ids` of a `state-store` step are read from a field of a
/// list; `None` otherwise.
///
/// @example `ids: "{{#with_phone.result.phones#}}"` where `with_phone` is a `list-operator` is a
/// problem; `"{{#phone_ids.ids#}}"` of a `code` step is not.
pub(super) fn ids_from_a_list_field(flow_yaml: &str) -> Option<String> {
    let nodes = nodes_of(flow_yaml)?;
    let wrong: Vec<String> = nodes
        .iter()
        .filter(|node| ID_STEPS.contains(&text(node, "type")))
        .filter_map(|node| {
            let (step, field) = list_field_read(text(node, "ids"), &nodes)?;
            Some(format!("step `{}`: `ids` reads `{field}` below the list of step `{step}`", text(node, "id")))
        })
        .collect();
    if wrong.is_empty() {
        return None;
    }
    Some(format!(
        "{}. A list has no such field (each of its items has), so the step gets no ids. Make the list of ids with \
         one small `code` step before it (`return {{ ids: items.map((item) => String(item.phone)) }}`, output `ids` \
         of type `any`) and read that: `ids: \"{{{{#<code step>.ids#}}}}\"`",
        wrong.join("; ")
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn flow(steps: &str) -> String {
        format!(
            "version: \"1\"\nname: t\ngraph:\n  nodes:\n    - {{ id: start, type: start }}\n    - {{ id: with_phone, \
             type: list-operator, variable: [start, places] }}\n{steps}\n  edges: []\n"
        )
    }

    const READS_ONLY: &str =
        "    - { id: fresh, type: state-store.filter_unseen, namespace: offers-sent, ids: \"{{#ids.ids#}}\", mark: false }";

    #[test]
    fn a_filter_that_only_reads_needs_a_mark_in_its_namespace() {
        let problem = never_marked(&flow(READS_ONLY)).unwrap();
        assert!(
            problem.starts_with("step `fresh` (namespace `offers-sent`) only reads which ids are new"),
            "{problem}"
        );
        assert!(problem.contains("nothing is ever remembered"), "{problem}");

        let elsewhere = format!(
            "{READS_ONLY}\n    - {{ id: remember, type: state-store.mark_seen, namespace: other, ids: [\"{{{{#each.item.phone#}}}}\"] }}"
        );
        assert!(never_marked(&flow(&elsewhere)).is_some(), "a mark in another namespace remembers something else");

        let marked = elsewhere.replace("namespace: other", "namespace: offers-sent");
        assert_eq!(never_marked(&flow(&marked)), None);
        // Left at its default the filter marks what it returns: nothing else is needed.
        assert_eq!(never_marked(&flow(&READS_ONLY.replace(", mark: false", ""))), None);
    }

    #[test]
    fn ids_are_read_from_a_list_of_ids_not_from_a_field_of_a_list() {
        let wrong = READS_ONLY.replace("{{#ids.ids#}}", "{{#with_phone.result.phones#}}");
        let problem = ids_from_a_list_field(&flow(&wrong)).unwrap();
        assert!(
            problem.starts_with("step `fresh`: `ids` reads `phones` below the list of step `with_phone`"),
            "{problem}"
        );
        assert!(problem.contains("one small `code` step"), "{problem}");

        assert_eq!(ids_from_a_list_field(&flow(READS_ONLY)), None);
        let whole = READS_ONLY.replace("{{#ids.ids#}}", "{{#with_phone.result#}}");
        assert_eq!(ids_from_a_list_field(&flow(&whole)), None, "the list itself is another matter");
    }

    #[test]
    fn the_reference_agent_reads_a_list_of_ids_and_marks_what_it_sent() {
        let reference = include_str!("../../fixtures/flows/maps_whatsapp_outreach.yaml");
        assert_eq!(never_marked(reference), None);
        assert_eq!(ids_from_a_list_field(reference), None);
    }

    /// What gpt-5.4-mini made (2026-12-10): a filter that only reads, ids from `result.phones`, no mark.
    #[test]
    fn the_document_that_never_remembered_trips_both_checks() {
        let document = include_str!("run_memory/fixtures/gpt-5-4-mini-never-marked.yaml");
        assert!(never_marked(document).unwrap().contains("step `not_sent_before`"));
        assert!(ids_from_a_list_field(document)
            .unwrap()
            .contains("reads `phones` below the list of step `with_phone`"));
    }
}
