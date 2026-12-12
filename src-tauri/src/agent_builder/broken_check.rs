//! A check step the model cannot write in a form that runs is left out, and the person is told.
//!
//! Round 18's first p2 build sent one error back six times (a `rule-check` that did not read) and ended with a
//! question the person could not answer and no agent. A check is a safety step, not the job: when the model returns
//! the same problem about one, the app takes that step out (its way in leads to what came after it), says which one
//! and why in `broken_check.yaml`, and the build goes on with the rest. Only a step that checks (`rule-check`,
//! `text-check`) is left out this way; a step that does the work is still the model's to repair.

use std::sync::OnceLock;

use serde::Deserialize;
use serde_json::Value as Json;

use super::language::Language;

/// Step types that only check what other steps made.
const CHECKS: [&str; 2] = ["rule-check", "text-check"];

#[derive(Debug, Deserialize)]
struct Words {
    left_out: String,
    unconnected: String,
    connected: String,
}

#[derive(Debug, Deserialize)]
struct Texts {
    en: Words,
    id: Words,
}

fn words(language: Language) -> &'static Words {
    static PARSED: OnceLock<Texts> = OnceLock::new();
    let texts = PARSED.get_or_init(|| {
        serde_saphyr::from_str::<Texts>(include_str!("broken_check.yaml")).expect("broken_check.yaml is valid")
    });
    if language == Language::Indonesian {
        &texts.id
    } else {
        &texts.en
    }
}

/// The step ids the problem names as a check: `` node `validate_numbers` (rule-check) ``.
fn named_checks(problem: &str) -> Vec<String> {
    let mut found = Vec::new();
    for kind in CHECKS {
        let mark = format!(" ({kind})");
        let mut rest = problem;
        while let Some(at) = rest.find(&mark) {
            let before = &rest[..at];
            if let Some(name) = before.strip_suffix('`').and_then(|text| text.rsplit('`').next()) {
                if !name.is_empty() && !found.contains(&name.to_owned()) {
                    found.push(name.to_owned());
                }
            }
            rest = &rest[at + mark.len()..];
        }
    }
    found
}

/// `flow_yaml` without the check steps `problem` names, their way in leading on to the steps after them, and the
/// sentence for the person; `None` when the problem names no check step the document has.
pub(super) fn leave_out(flow_yaml: &str, problem: &str, language: Language) -> Option<(String, String)> {
    let named = named_checks(problem);
    if named.is_empty() {
        return None;
    }
    let mut document = serde_saphyr::from_str::<Json>(flow_yaml).ok()?;
    let graph = document.get_mut("graph")?.as_object_mut()?;
    let nodes = graph.get_mut("nodes")?.as_array_mut()?;
    let mut removed: Vec<(String, String)> = Vec::new();
    for id in &named {
        let Some(at) = nodes.iter().position(|node| node.get("id").and_then(Json::as_str) == Some(id)) else {
            continue;
        };
        let kind = nodes[at].get("type").and_then(Json::as_str).unwrap_or_default();
        if !CHECKS.contains(&kind) {
            continue;
        }
        let title = nodes[at].get("title").and_then(Json::as_str).unwrap_or(id).to_owned();
        nodes.remove(at);
        removed.push((id.clone(), title));
    }
    if removed.is_empty() {
        return None;
    }
    for (id, _) in &removed {
        join_around(graph, id);
    }
    // What the run outputs from a step that is gone is gone with it (item 378: `end` read `cek_data_rekap.flags` of a left
    // out check, and the document was refused again for it).
    let gone: Vec<&str> = removed.iter().map(|(id, _)| id.as_str()).collect();
    for node in nodes_mut(graph) {
        if node.get("type").and_then(Json::as_str) != Some("end") {
            continue;
        }
        if let Some(outputs) = node.get_mut("outputs").and_then(Json::as_array_mut) {
            outputs.retain(|output| {
                let source = output.pointer("/value_selector/0").and_then(Json::as_str);
                !source.is_some_and(|source| gone.contains(&source))
            });
        }
    }
    let yaml = serde_saphyr::to_string(&document).ok()?;
    let steps = removed.iter().map(|(id, title)| format!("\"{title}\" ({id})")).collect::<Vec<_>>().join(", ");
    Some((yaml, words(language).left_out.replace("{steps}", &steps)))
}

fn nodes_mut(graph: &mut serde_json::Map<String, Json>) -> impl Iterator<Item = &mut Json> {
    graph.get_mut("nodes").and_then(Json::as_array_mut).into_iter().flatten()
}

/// `flow_yaml` without the steps that no edge touches (a step that is not `start` or `end`, not in a loop body, and
/// that no other step reads), and the sentence for the person. Such a step can never run: the model left it behind
/// when it meant to remove or replace it (round 18's p2 said twice that it removed one). `None` when there is none.
pub(super) fn drop_unconnected(flow_yaml: &str, language: Language) -> Option<(String, String)> {
    let mut document = serde_saphyr::from_str::<Json>(flow_yaml).ok()?;
    let graph = document.get_mut("graph")?.as_object_mut()?;
    let edges = graph.get("edges")?.as_array()?.clone();
    if edges.is_empty() {
        return None;
    }
    let nodes = graph.get_mut("nodes")?.as_array_mut()?;
    let touched = |id: &str| {
        edges.iter().any(|edge| {
            edge.get("source").and_then(Json::as_str) == Some(id)
                || edge.get("target").and_then(Json::as_str) == Some(id)
        })
    };
    let all = nodes.clone();
    let is_read = |id: &str| {
        all.iter().any(|other| {
            other.get("id").and_then(Json::as_str) != Some(id)
                && (other.to_string().contains(&format!("#{id}.")) || other.to_string().contains(&format!("\"{id}\"")))
        })
    };
    let mut removed: Vec<(String, String)> = Vec::new();
    nodes.retain(|node| {
        let id = node.get("id").and_then(Json::as_str).unwrap_or_default();
        let kind = node.get("type").and_then(Json::as_str).unwrap_or_default();
        let loose = !id.is_empty()
            && !matches!(kind, "start" | "end" | "iteration-start" | "loop-start")
            && node.get("parent").is_none()
            && !touched(id)
            && !is_read(id);
        if loose {
            let title = node.get("title").and_then(Json::as_str).unwrap_or(id).to_owned();
            removed.push((id.to_owned(), title));
        }
        !loose
    });
    if removed.is_empty() {
        return None;
    }
    let steps = removed.iter().map(|(id, title)| format!("\"{title}\" ({id})")).collect::<Vec<_>>().join(", ");
    Some((serde_saphyr::to_string(&document).ok()?, words(language).unconnected.replace("{steps}", &steps)))
}

/// The ids of the steps no edge touches and nothing reads, as [`drop_unconnected`] takes them out.
fn loose_steps(graph: &serde_json::Map<String, Json>) -> Vec<String> {
    let (Some(edges), Some(nodes)) =
        (graph.get("edges").and_then(Json::as_array), graph.get("nodes").and_then(Json::as_array))
    else {
        return Vec::new();
    };
    if edges.is_empty() {
        return Vec::new();
    }
    let touched = |id: &str| {
        edges.iter().any(|edge| {
            edge.get("source").and_then(Json::as_str) == Some(id)
                || edge.get("target").and_then(Json::as_str) == Some(id)
        })
    };
    let is_read = |id: &str| {
        nodes.iter().any(|other| {
            other.get("id").and_then(Json::as_str) != Some(id)
                && (other.to_string().contains(&format!("#{id}.")) || other.to_string().contains(&format!("\"{id}\"")))
        })
    };
    nodes
        .iter()
        .filter_map(|node| {
            let id = node.get("id").and_then(Json::as_str).unwrap_or_default();
            let kind = node.get("type").and_then(Json::as_str).unwrap_or_default();
            let loose = !id.is_empty()
                && !matches!(kind, "start" | "end" | "iteration-start" | "loop-start")
                && node.get("parent").is_none()
                && !touched(id)
                && !is_read(id);
            loose.then(|| id.to_owned())
        })
        .collect()
}

/// A sentence about steps the app took out of the document, with the ids it speaks of.
///
/// A build or a change can take several rounds, and a later round may write a step back (item 378's uc05: the first
/// round's sentence said "I took out the step post_to_slack" and the final document had it again): the sentence is
/// only told when the final document still lacks the steps it names.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct TakenOut {
    pub note: String,
    pub ids: Vec<String>,
}

/// The sentence `note` about the steps that `before` has and `after` does not; `None` when no step went.
pub(super) fn taken_out(before: &str, after: &str, note: &str) -> Option<TakenOut> {
    let kept = ids_of(after);
    let ids: Vec<String> = ids_of(before).into_iter().filter(|id| !kept.contains(id)).collect();
    (!ids.is_empty()).then(|| TakenOut { note: note.to_owned(), ids })
}

/// `plain` and the sentences of `taken_out` that are still true of `flow_yaml`: one whose steps are all back in the
/// document is left out, one with a step still missing is kept.
pub(super) fn notes_still_true(plain: &[String], taken_out: &[TakenOut], flow_yaml: &str) -> Vec<String> {
    let present = ids_of(flow_yaml);
    let mut notes: Vec<String> = plain.to_vec();
    for entry in taken_out {
        let all_back = entry.ids.iter().all(|id| present.contains(id));
        if !all_back && !notes.contains(&entry.note) {
            notes.push(entry.note.clone());
        }
    }
    notes
}

fn ids_of(document: &str) -> Vec<String> {
    let Ok(document) = serde_saphyr::from_str::<Json>(document) else { return Vec::new() };
    document
        .pointer("/graph/nodes")
        .and_then(Json::as_array)
        .map(|nodes| nodes.iter().filter_map(|node| node.get("id").and_then(Json::as_str).map(str::to_owned)).collect())
        .unwrap_or_default()
}

/// How many steps lie between `start` and each step, following the plain edges (the longest way, so a step read by
/// two others comes after both).
fn depths(nodes: &[Json], edges: &[Json]) -> std::collections::HashMap<String, usize> {
    let mut depth: std::collections::HashMap<String, usize> = std::collections::HashMap::new();
    depth.insert("start".to_owned(), 0);
    for _ in 0..nodes.len() + 1 {
        let mut moved = false;
        for edge in edges {
            let (Some(source), Some(target)) =
                (edge.get("source").and_then(Json::as_str), edge.get("target").and_then(Json::as_str))
            else {
                continue;
            };
            let Some(from) = depth.get(source).copied() else { continue };
            if depth.get(target).is_none_or(|known| *known < from + 1) && from < nodes.len() {
                depth.insert(target.to_owned(), from + 1);
                moved = true;
            }
        }
        if !moved {
            break;
        }
    }
    depth
}

/// Whether an edge is a plain "then" (no handle or condition): the only kind a step can be put into.
fn is_plain(edge: &Json) -> bool {
    edge.as_object().is_some_and(|fields| fields.keys().all(|key| key == "source" || key == "target"))
}

/// Puts the loose step `id` into the way of the steps: after the step it reads last, or before `end`.
/// `false` when no plain edge can take it (the way branches there).
fn splice(graph: &mut serde_json::Map<String, Json>, id: &str) -> Option<String> {
    let nodes = graph.get("nodes")?.as_array()?.clone();
    let edges = graph.get("edges")?.as_array()?.clone();
    let node = nodes.iter().find(|node| node.get("id").and_then(Json::as_str) == Some(id))?;
    let known: Vec<&str> = nodes.iter().filter_map(|other| other.get("id").and_then(Json::as_str)).collect();
    let reads: Vec<String> = super::draft_audit::selectors_read(node)
        .into_iter()
        .filter_map(|path| path.into_iter().next())
        .filter(|read| read != id && known.contains(&read.as_str()) && read != "start" && read != "end")
        .collect();
    let depth = depths(&nodes, &edges);
    let after_read = reads.iter().filter(|read| depth.contains_key(*read)).max_by_key(|read| depth[*read]).cloned();
    // The step the way into `end` comes from, when the job has one way out.
    let into_end: Vec<&Json> =
        edges.iter().filter(|edge| edge.get("target").and_then(Json::as_str) == Some("end")).collect();
    let before_end = match into_end.as_slice() {
        [only] if is_plain(only) => only.get("source").and_then(Json::as_str).map(str::to_owned),
        _ => None,
    };
    let after = |predecessor: &str| -> Option<&Json> {
        let ways: Vec<&Json> =
            edges.iter().filter(|edge| edge.get("source").and_then(Json::as_str) == Some(predecessor)).collect();
        match ways.as_slice() {
            [only] if is_plain(only) => Some(*only),
            _ => None,
        }
    };
    let (predecessor, way) = after_read
        .as_deref()
        .and_then(|read| after(read).map(|way| (read.to_owned(), way)))
        .or_else(|| before_end.as_deref().and_then(|last| after(last).map(|way| (last.to_owned(), way))))?;
    let target = way.get("target")?.clone();
    let list = graph.get_mut("edges")?.as_array_mut()?;
    let at = list.iter().position(|edge| edge == way)?;
    list[at] = serde_json::json!({ "source": predecessor, "target": id });
    list.insert(at + 1, serde_json::json!({ "source": id, "target": target }));
    Some(predecessor)
}

/// [`drop_unconnected`], except that a step the change just added is connected instead of taken out: a step with no
/// edge that is new in this document (not in `previous`) is what the model meant to add and forgot to wire in, and the
/// round of item 375 lost the step that drafts a reply (uc04) and the one that posts to Slack (uc05) this way, with one
/// sentence in the chat. One that was already there and lost its edges is what the model meant to remove, as before.
///
/// Returns the document and one sentence for each thing done.
pub(super) fn mend_unconnected(
    flow_yaml: &str,
    previous: Option<&str>,
    language: Language,
) -> Option<(String, Vec<String>)> {
    let mut document = serde_saphyr::from_str::<Json>(flow_yaml).ok()?;
    let before: Vec<String> = previous.map(ids_of).unwrap_or_default();
    let graph = document.get_mut("graph")?.as_object_mut()?;
    let loose = loose_steps(graph);
    let mut connected: Vec<(String, String)> = Vec::new();
    for id in loose.iter().filter(|id| !before.contains(id)) {
        let title = graph
            .get("nodes")
            .and_then(Json::as_array)
            .and_then(|nodes| nodes.iter().find(|node| node.get("id").and_then(Json::as_str) == Some(id)))
            .and_then(|node| node.get("title").and_then(Json::as_str))
            .unwrap_or(id)
            .to_owned();
        if splice(graph, id).is_some() {
            connected.push((id.clone(), title));
        }
    }
    let mut notes = Vec::new();
    if !connected.is_empty() {
        let steps = connected.iter().map(|(id, title)| format!("\"{title}\" ({id})")).collect::<Vec<_>>().join(", ");
        notes.push(words(language).connected.replace("{steps}", &steps));
    }
    let kept = serde_saphyr::to_string(&document).ok()?;
    match drop_unconnected(&kept, language) {
        Some((dropped, note)) => {
            notes.push(note);
            Some((dropped, notes))
        }
        None if connected.is_empty() => None,
        None => Some((kept, notes)),
    }
}

/// Takes the edges of the step `id` out of the graph (the step itself is already gone): what led into it now leads to
/// what it led to.
pub(super) fn join_around(graph: &mut serde_json::Map<String, Json>, id: &str) {
    let Some(edges) = graph.get_mut("edges").and_then(Json::as_array_mut) else { return };
    let ways_in: Vec<Json> =
        edges.iter().filter(|edge| edge.get("target").and_then(Json::as_str) == Some(id)).cloned().collect();
    let ways_on: Vec<Json> =
        edges.iter().filter(|edge| edge.get("source").and_then(Json::as_str) == Some(id)).cloned().collect();
    edges.retain(|edge| {
        edge.get("target").and_then(Json::as_str) != Some(id) && edge.get("source").and_then(Json::as_str) != Some(id)
    });
    for way_in in &ways_in {
        for way_on in &ways_on {
            let mut joined = way_in.clone();
            if let (Some(object), Some(target)) = (joined.as_object_mut(), way_on.get("target")) {
                object.insert("target".to_owned(), target.clone());
            }
            if !edges.contains(&joined) {
                edges.push(joined);
            }
        }
    }
}

#[cfg(test)]
mod tests;
