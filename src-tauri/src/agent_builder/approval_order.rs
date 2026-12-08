//! A person's approval comes before the step that saves or sends.
//!
//! Both runs of the twelfth retest asked for "approve before it is saved" and neither document had a
//! `human-input` step: the model wrote the sentence in its reply and left the step out (a repair for it
//! failed in turn three). The app already adds an approval before a step that sends a message; a
//! request that asks for one before the deck or a file is saved gets none. This check sends a draft back when
//! the request asks for approval and a step that saves (the deck fill, a file write) has no `human-input`
//! anywhere before it on the graph. Waivable and soft ([`super::waivers`]), and said to the person.
//!
//! The words of a request and the steps that save are in `approval_cues.yaml`, not in code.

use std::collections::{BTreeMap, BTreeSet};
use std::sync::OnceLock;

use serde::Deserialize;
use serde_json::Value as Json;

const CUES: &str = include_str!("approval_cues.yaml");

#[derive(Debug, Deserialize)]
struct Cues {
    cues: Vec<String>,
    saves: Vec<String>,
}

fn cues() -> &'static Cues {
    static PARSED: OnceLock<Cues> = OnceLock::new();
    PARSED.get_or_init(|| {
        serde_saphyr::from_str::<Cues>(CUES).unwrap_or_else(|error| {
            log::error!("approval_cues.yaml is not valid: {error}");
            Cues { cues: Vec::new(), saves: Vec::new() }
        })
    })
}

fn asks_for_approval(request: &str) -> bool {
    let lowered = request.to_lowercase();
    let spoken: Vec<&str> =
        lowered.split(|character: char| !character.is_alphanumeric()).filter(|word| !word.is_empty()).collect();
    // A cue is a run of whole words: "cek dulu" is not in "dicek dulu".
    cues().cues.iter().any(|cue| {
        let words: Vec<&str> = cue.split_whitespace().collect();
        !words.is_empty() && spoken.windows(words.len()).any(|window| window == words.as_slice())
    })
}

/// The ids of every step that comes before `step` on the graph.
fn ancestors(edges: &[Json], step: &str) -> BTreeSet<String> {
    let mut parents: BTreeMap<&str, Vec<&str>> = BTreeMap::new();
    for edge in edges {
        if let (Some(source), Some(target)) =
            (edge.get("source").and_then(Json::as_str), edge.get("target").and_then(Json::as_str))
        {
            parents.entry(target).or_default().push(source);
        }
    }
    let mut seen: BTreeSet<String> = BTreeSet::new();
    let mut pending = vec![step];
    while let Some(next) = pending.pop() {
        for parent in parents.get(next).into_iter().flatten() {
            if seen.insert((*parent).to_owned()) {
                pending.push(parent);
            }
        }
    }
    seen
}

/// The problem to send back when the request asks for approval and a step that saves has none before it.
pub(super) fn approval_problem(flow_yaml: &str, request: &str) -> Option<String> {
    if !asks_for_approval(request) {
        return None;
    }
    let document: Json = serde_saphyr::from_str(flow_yaml).ok()?;
    let nodes = document.pointer("/graph/nodes")?.as_array()?;
    let edges = document.pointer("/graph/edges").and_then(Json::as_array).cloned().unwrap_or_default();
    let human: BTreeSet<&str> = nodes
        .iter()
        .filter(|node| node.get("type").and_then(Json::as_str) == Some("human-input"))
        .filter_map(|node| node.get("id").and_then(Json::as_str))
        .collect();
    let mut left: Vec<String> = Vec::new();
    for node in nodes {
        let (Some(id), Some(kind)) = (node.get("id").and_then(Json::as_str), node.get("type").and_then(Json::as_str))
        else {
            continue;
        };
        if !cues().saves.iter().any(|saves| saves == kind) {
            continue;
        }
        if !ancestors(&edges, id).iter().any(|before| human.contains(before.as_str())) {
            left.push(format!("step `{id}` ({kind})"));
        }
    }
    (!left.is_empty()).then(|| {
        format!(
            "The request asks for approval before the result is saved, and {} has no `human-input` before it. Add a \
             `human-input` after the checks and before it that shows what will be saved (the written text and the flags \
             of the checks, as `{{{{#<step>.output#}}}}` references) with `approve` and `skip` actions, and connect only \
             the approving action to the step that saves. Say in your opening sentences that the person approves first",
            left.join(", ")
        )
    })
}

#[cfg(test)]
mod tests;
