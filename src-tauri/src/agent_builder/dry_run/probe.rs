//! A plugin step the trial could not reach, tried on its own.
//!
//! The trial runs the document with the steps whose inputs it can make. A step that reads what a step it cannot run gives
//! (the messages of a mailbox, a loop over them) is left out with it, and so was `pii-mask.mask` with `detect: [phone,
//! credit_card]` in item 378's rerun 8 (uc04): the plugin refuses `credit_card` the moment it is called, whatever it is
//! given, and every run of the saved agent stopped there. The step that needs no credential and sends nothing is run on its
//! own, with a sample text where it read another step, to see whether the plugin accepts the settings the document wrote.
//! Only a refusal that names a setting the document wrote is a finding: what the sample text itself causes is not.

use std::collections::BTreeSet;
use std::sync::LazyLock;
use std::time::Duration;

use regex::Regex;
use serde_json::{json, Value as Json};

use super::{run_collecting, subflow, Failure, StepOutputs};
use crate::storage::Database;

/// What a step reads of another step is, for the probe, this text.
const SAMPLE_TEXT: &str = "sample text";
/// The most steps tried on their own for one draft.
const MOST_PROBES: usize = 6;
/// The longest one probe may take.
const PROBE_SECONDS: u64 = 30;

static REFERENCE: LazyLock<Option<Regex>> = LazyLock::new(|| Regex::new(r"\{\{#[^#}]*#\}\}").ok());

/// A step to try on its own.
#[derive(Debug, Clone, PartialEq)]
pub(super) struct Probe {
    pub id: String,
    pub kind: String,
    pub yaml: String,
    /// The names and the text values of the settings the document wrote for the step (not what it reads of other steps):
    /// a refusal is a finding when it names one of them.
    pub written: Vec<String>,
}

/// Whether `value` is a selector (`[step, data, field]`) of one of `ids`.
fn is_selector(items: &[Json], ids: &BTreeSet<String>) -> bool {
    items.len() >= 2
        && items.iter().all(|item| item.as_str().is_some_and(|text| !text.is_empty() && !text.contains(' ')))
        && items[0].as_str().is_some_and(|first| ids.contains(first) || first == "start")
}

/// `value` with what it reads of other steps made the sample text, and whether anything was replaced.
fn without_reads(value: &Json, ids: &BTreeSet<String>) -> (Json, bool) {
    match value {
        Json::String(text) => match REFERENCE.as_ref() {
            Some(pattern) if pattern.is_match(text) => (json!(pattern.replace_all(text, SAMPLE_TEXT)), true),
            _ => (value.clone(), false),
        },
        Json::Array(items) if is_selector(items, ids) => (json!(SAMPLE_TEXT), true),
        Json::Array(items) => {
            let parts: Vec<(Json, bool)> = items.iter().map(|item| without_reads(item, ids)).collect();
            let changed = parts.iter().any(|(_, changed)| *changed);
            (Json::Array(parts.into_iter().map(|(item, _)| item).collect()), changed)
        }
        Json::Object(fields) => {
            let parts: Vec<(String, Json, bool)> = fields
                .iter()
                .map(|(key, field)| {
                    let (field, changed) = without_reads(field, ids);
                    (key.clone(), field, changed)
                })
                .collect();
            let changed = parts.iter().any(|(_, _, changed)| *changed);
            (Json::Object(parts.into_iter().map(|(key, field, _)| (key, field)).collect()), changed)
        }
        other => (other.clone(), false),
    }
}

/// The names and text values a step's own settings hold, for the fields that read nothing.
fn written_settings(node: &Json, ids: &BTreeSet<String>) -> Vec<String> {
    let mut written = Vec::new();
    let Some(fields) = node.as_object() else { return written };
    for (key, value) in fields.iter().filter(|(key, _)| !matches!(key.as_str(), "id" | "type" | "title" | "parent")) {
        let (_, reads) = without_reads(value, ids);
        if reads {
            continue;
        }
        written.push(key.clone());
        let mut texts = Vec::new();
        collect_texts(value, &mut texts);
        written.extend(texts.into_iter().filter(|text| text.chars().count() >= 3));
    }
    written
}

fn collect_texts(value: &Json, found: &mut Vec<String>) {
    match value {
        Json::String(text) => found.push(text.clone()),
        Json::Array(items) => items.iter().for_each(|item| collect_texts(item, found)),
        Json::Object(fields) => fields.values().for_each(|item| collect_texts(item, found)),
        _ => {}
    }
}

/// The steps of the draft to try on their own: plugin steps that need no credential and send nothing (the trial's own rule),
/// that the trial did not run (`kept`), each as a small document of its own. At most [`MOST_PROBES`].
pub(super) fn candidates(flow_yaml: &str, kept: &[String], config: &super::TrialConfig) -> Vec<Probe> {
    let Ok(document) = serde_saphyr::from_str::<Json>(flow_yaml) else { return Vec::new() };
    let Some(nodes) = document.pointer("/graph/nodes").and_then(Json::as_array) else { return Vec::new() };
    let ids: BTreeSet<String> =
        nodes.iter().filter_map(|node| node.get("id").and_then(Json::as_str)).map(str::to_owned).collect();
    let mut probes = Vec::new();
    for node in nodes {
        let (Some(id), Some(kind)) = (node.get("id").and_then(Json::as_str), node.get("type").and_then(Json::as_str))
        else {
            continue;
        };
        if kept.iter().any(|kept| kept == id) || !subflow::runs_in_the_trial(kind, config) {
            continue;
        }
        let (mut step, _) = without_reads(node, &ids);
        if let Some(fields) = step.as_object_mut() {
            fields.remove("parent");
        }
        let written = written_settings(node, &ids);
        if written.is_empty() {
            continue;
        }
        let yaml = serde_saphyr::to_string(&json!({
            "version": "1",
            "name": "probe",
            "graph": {
                "nodes": [
                    { "id": "start", "type": "start", "variables": [] },
                    step,
                    { "id": "probe_end", "type": "end", "outputs": [] },
                ],
                "edges": [ { "source": "start", "target": id }, { "source": id, "target": "probe_end" } ],
            },
        }));
        let Ok(yaml) = yaml else { continue };
        probes.push(Probe { id: id.to_owned(), kind: kind.to_owned(), yaml, written });
        if probes.len() >= MOST_PROBES {
            break;
        }
    }
    probes
}

/// What trying a step on its own found.
pub(super) enum Found {
    /// The plugin refused a setting the document wrote: the step's id and what the plugin said.
    Refused(String, String),
    /// A plugin the probe needs is not installed: the names.
    Missing(Vec<String>),
    /// Nothing to say about the step.
    Nothing,
}

/// Tries `probe` on its own.
pub(super) async fn run(db: &Database, probe: &Probe) -> Found {
    let steps = vec![(probe.id.clone(), probe.kind.clone())];
    let subflow = subflow::Subflow { yaml: probe.yaml.clone(), inputs: Vec::new(), steps };
    let mut outputs = StepOutputs::new();
    let ended = tokio::time::timeout(
        Duration::from_secs(PROBE_SECONDS),
        run_collecting(db, &subflow, Default::default(), &[], &mut outputs),
    )
    .await;
    match ended {
        Ok(Err(Failure::Missing(names))) => Found::Missing(names),
        Ok(Err(Failure::Step { id, error, error_type })) if error_type == "invalid_input" && id == probe.id => {
            if probe.written.iter().any(|written| error.contains(written.as_str())) {
                Found::Refused(id, error)
            } else {
                Found::Nothing
            }
        }
        _ => Found::Nothing,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const MAILBOX: &str = r#"
version: "1"
name: sorter
graph:
  nodes:
    - { id: start, type: start, variables: [] }
    - { id: inbox, type: email.list_messages, folder: INBOX }
    - id: each
      type: iteration
      iterator_selector: [inbox, data, messages]
    - { id: mask_subject, type: pii-mask.mask, parent: each, text: "{{#each.item.subject#}}", detect: [phone, credit_card] }
    - { id: tell, type: pii-mask.mask, text: [inbox, data], detect: [email] }
    - { id: end, type: end, outputs: [] }
  edges:
    - { source: start, target: inbox }
"#;

    #[test]
    fn a_step_the_trial_could_not_reach_is_a_small_document_of_its_own_with_a_sample_where_it_read_another_step() {
        let config = super::super::trial_config();
        let probes = candidates(MAILBOX, &["start".into()], config);
        let ids: Vec<&str> = probes.iter().map(|probe| probe.id.as_str()).collect();
        // The mailbox read needs a credential and is not tried; the two masks need none.
        assert_eq!(ids, ["mask_subject", "tell"], "{probes:?}");
        let mask = &probes[0];
        assert!(mask.yaml.contains("sample text") && !mask.yaml.contains("each.item.subject"), "{}", mask.yaml);
        assert!(!mask.yaml.contains("parent:"), "the loop it was in is not part of the probe: {}", mask.yaml);
        // What the document wrote for the step is what a refusal must name to count.
        assert!(
            mask.written.iter().any(|name| name == "detect") && mask.written.iter().any(|name| name == "credit_card")
        );
        assert!(
            !mask.written.iter().any(|name| name == "text"),
            "what it read of another step is not written by the document"
        );
        // A step the trial ran is not tried again.
        assert!(candidates(MAILBOX, &["mask_subject".into(), "tell".into()], config).is_empty());
    }
}
