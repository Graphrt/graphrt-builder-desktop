//! What the person's workbooks hold, in front of the narrative and its number check.
//!
//! Round 24's agent read the summary tab of the detail workbook for its text and the other tabs only for the deck
//! (`New Vs Existing`, `Uplift`) or only in SQL (`Segment Summary Collab`, `Uplift Summary`): the text could not quote
//! the figures of those tabs, and the check of its numbers had nothing to compare them with. The reference agent's
//! facts have them. Nothing here names a sheet: the workbooks the person attached say which tabs there are
//! ([`ExampleFileInfo::extract_sheets`] for tabs made of blocks) and the draft says which it reads.
//!
//! - A tab made of blocks that the draft does not give to its narrative gets a step of its own that reads it with
//!   `digest: true` (one line per value), placed before the narrative.
//! - A tab the draft reads with `excel-csv.read` for its SQL is given to the narrative as its rows.
//! - Both are added to the narrative's prompt and to the `facts` its `grounding` checks the numbers against; the
//!   check for emails and phone numbers before a model reads cells ([`super::block_checks::add_personal_data_checks`])
//!   then stands between them, as it does for any other step.
//!
//! A figure that is in none of the tabs is not computed: no definition is added here. The reply says so
//! ([`note`]), so the person knows what the text cannot quote.

use serde_json::{json, Value as Json};

use super::file_structure::ExampleFileInfo;
use super::language::Language;

const BLOCKS: &str = "excel-csv.extract_blocks";
const READ: &str = "excel-csv.read";
/// Most tabs added to one narrative: more would make the prompt a copy of the workbook.
const MOST_TABS: usize = 4;

fn id_of(node: &Json) -> &str {
    node.get("id").and_then(Json::as_str).unwrap_or_default()
}

fn kind_of(node: &Json) -> &str {
    node.get("type").and_then(Json::as_str).unwrap_or_default()
}

/// The narrative steps: model steps whose `grounding` checks the numbers of their text.
fn narratives(nodes: &[Json]) -> Vec<usize> {
    nodes
        .iter()
        .enumerate()
        .filter(|(_, node)| kind_of(node) == "llm" && node.get("grounding").is_some_and(Json::is_object))
        .map(|(at, _)| at)
        .collect()
}

/// Whether the narrative reads the step in its prompt or its grounding.
fn reads(narrative: &Json, id: &str) -> bool {
    let reference = format!("{{{{#{id}.");
    let in_prompt = narrative
        .get("prompt_template")
        .and_then(Json::as_array)
        .into_iter()
        .flatten()
        .any(|message| message.get("text").and_then(Json::as_str).is_some_and(|text| text.contains(&reference)));
    let in_facts = narrative
        .pointer("/grounding/facts")
        .and_then(Json::as_array)
        .into_iter()
        .flatten()
        .any(|fact| fact.as_array().and_then(|path| path.first()).and_then(Json::as_str) == Some(id));
    in_prompt || in_facts
}

/// What was added, for the reply.
#[derive(Debug, Default, PartialEq, Eq)]
pub(super) struct Added {
    pub tabs: Vec<String>,
}

/// `flow_yaml` with the tabs of the person's workbooks the narrative does not read added to it; the tabs added.
pub(super) fn add(flow_yaml: String, files: &[ExampleFileInfo], keep_rows_from_model: bool) -> (String, Added) {
    let Ok(Json::Object(mut document)) = serde_saphyr::from_str::<Json>(&flow_yaml) else {
        return (flow_yaml, Added::default());
    };
    let Some(graph) = document.get_mut("graph").and_then(Json::as_object_mut) else {
        return (flow_yaml, Added::default());
    };
    let mut nodes: Vec<Json> = graph.get("nodes").and_then(Json::as_array).cloned().unwrap_or_default();
    let mut edges: Vec<Json> = graph.get("edges").and_then(Json::as_array).cloned().unwrap_or_default();
    let mut added = Added::default();
    for narrative_at in narratives(&nodes) {
        let narrative_id = id_of(&nodes[narrative_at]).to_owned();
        // What runs after the narrative cannot be read by it: a step there is not used, and the tab gets a step of its own.
        let after = descendants(&edges, &narrative_id);
        let mut wanted: Vec<(String, String, String, String)> = Vec::new(); // (step id, tab, prompt reference, fact path leaf)
                                                                            // The tabs made of blocks no step of the draft gives the narrative.
        for workbook in files.iter().filter(|file| !file.extract_sheets.is_empty()) {
            let Some(input) = workbook_input(&nodes, workbook) else { continue };
            for sheet in &workbook.extract_sheets {
                let existing = nodes.iter().find(|node| {
                    !after.contains(id_of(node))
                        && kind_of(node) == BLOCKS
                        && node.get("sheet").and_then(Json::as_str) == Some(sheet.sheet.as_str())
                        && node.get("input").and_then(Json::as_str) == Some(input.as_str())
                });
                match existing {
                    Some(node) if reads(&nodes[narrative_at], id_of(node)) => {}
                    Some(node) => {
                        // A step that reads it already (the deck's blocks): its digest is what the narrative needs.
                        wanted.push((id_of(node).to_owned(), sheet.sheet.clone(), "digest".into(), "facts".into()));
                    }
                    None => {
                        let mut id = format!(
                            "digest_{}",
                            nodes.iter().filter(|node| id_of(node).starts_with("digest_")).count() + 1
                        );
                        while nodes.iter().any(|node| id_of(node) == id) {
                            id.push('_');
                        }
                        nodes.push(json!({
                            "id": id, "type": BLOCKS, "title": format!("Read the tab {}", sheet.sheet),
                            "input": input, "sheet": sheet.sheet, "name_from": sheet.name_from, "digest": true
                        }));
                        edges.push(json!({ "source": "start", "target": id }));
                        wanted.push((id, sheet.sheet.clone(), "digest".into(), "facts".into()));
                    }
                }
            }
        }
        // The tabs the draft reads for its SQL only: their rows.
        let rows: Vec<(String, String)> = nodes
            .iter()
            .filter(|node| kind_of(node) == READ)
            .filter(|node| node.get("input").and_then(Json::as_str).is_some_and(|input| workbook_of(input, files)))
            .map(|node| {
                (id_of(node).to_owned(), node.get("sheet").and_then(Json::as_str).unwrap_or("sheet").to_owned())
            })
            .collect();
        // The rows of a tab are cells of the person's file: when the request keeps personal data from the model, or a
        // file holds some, the narrative gets the figures the queries made and not the rows (item 378: uc03's narrative
        // read the notes column of the sales tab, with customers' phone numbers, and its trial run was refused).
        let rows = if keep_rows_from_model { Vec::new() } else { rows };
        for (id, sheet) in rows {
            if !reads(&nodes[narrative_at], &id) && !after.contains(&id) {
                wanted.push((id, sheet, "rows".into(), "rows".into()));
            }
        }
        wanted.retain(|(id, ..)| !reads(&nodes[narrative_at], id));
        wanted.truncate(MOST_TABS);
        for (id, tab, prompt_leaf, fact_leaf) in wanted {
            if let Some(node) = nodes.iter_mut().find(|node| id_of(node) == id && kind_of(node) == BLOCKS) {
                node["digest"] = json!(true);
            }
            append_to_prompt(&mut nodes[narrative_at], &format!("\n{tab} tab:\n{{{{#{id}.data.{prompt_leaf}#}}}}"));
            add_fact(&mut nodes[narrative_at], &id, &fact_leaf);
            // It runs before the narrative: a direct edge, which the check for personal data then stands in.
            if !edges.iter().any(|edge| {
                edge.get("source").and_then(Json::as_str) == Some(id.as_str())
                    && edge.get("target").and_then(Json::as_str) == Some(narrative_id.as_str())
            }) {
                edges.push(json!({ "source": id, "target": narrative_id }));
            }
            added.tabs.push(tab);
        }
    }
    if added.tabs.is_empty() {
        return (flow_yaml, added);
    }
    added.tabs.dedup();
    graph.insert("nodes".into(), Json::Array(nodes));
    graph.insert("edges".into(), Json::Array(edges));
    match serde_saphyr::to_string(&Json::Object(document)) {
        Ok(yaml) => {
            log::info!("the narrative reads {} more tab(s) of the workbooks", added.tabs.len());
            (yaml, added)
        }
        Err(error) => {
            log::warn!("could not write the document back after adding the tabs of the workbooks: {error}");
            (flow_yaml, Added::default())
        }
    }
}

/// The steps that run after `from`: every step an edge leads to, and the steps after those.
fn descendants(edges: &[Json], from: &str) -> std::collections::BTreeSet<String> {
    let mut found = std::collections::BTreeSet::new();
    let mut open = vec![from.to_owned()];
    while let Some(current) = open.pop() {
        for edge in edges {
            if edge.get("source").and_then(Json::as_str) == Some(current.as_str()) {
                if let Some(target) = edge.get("target").and_then(Json::as_str) {
                    if found.insert(target.to_owned()) {
                        open.push(target.to_owned());
                    }
                }
            }
        }
    }
    found
}

/// Whether a step's `input` (`uploads/{{#start.detail#}}`) is the one of an attached workbook of several tabs.
fn workbook_of(input: &str, files: &[ExampleFileInfo]) -> bool {
    let lowered = input.to_lowercase();
    // The input names a start variable, not a file: a workbook is any attached file with tabs.
    files.iter().any(|file| !file.sheets.is_empty()) && !lowered.ends_with(".csv")
}

/// The `input` an existing step of the draft uses to read a tab of `workbook`.
fn workbook_input(nodes: &[Json], workbook: &ExampleFileInfo) -> Option<String> {
    nodes.iter().find_map(|node| {
        let kind = kind_of(node);
        let sheet = node.get("sheet").and_then(Json::as_str)?;
        (kind == BLOCKS || kind == READ).then_some(())?;
        workbook
            .sheets
            .iter()
            .any(|known| known == sheet)
            .then(|| node.get("input").and_then(Json::as_str).map(str::to_owned))?
    })
}

fn append_to_prompt(narrative: &mut Json, text: &str) {
    let Some(messages) = narrative.get_mut("prompt_template").and_then(Json::as_array_mut) else { return };
    let Some(user) =
        messages.iter_mut().rev().find(|message| message.get("role").and_then(Json::as_str) == Some("user"))
    else {
        return;
    };
    let current = user.get("text").and_then(Json::as_str).unwrap_or_default().to_owned();
    user["text"] = json!(format!("{}\n{}", current.trim_end(), text.trim_start_matches('\n')));
}

fn add_fact(narrative: &mut Json, id: &str, leaf: &str) {
    let Some(grounding) = narrative.get_mut("grounding").and_then(Json::as_object_mut) else { return };
    let facts = grounding.entry("facts").or_insert_with(|| json!([]));
    if let Some(list) = facts.as_array_mut() {
        list.push(json!([id, "data", leaf]));
    }
}

/// The sentence of the reply about what the text can now quote, and what it cannot.
pub(super) fn note(added: &Added, language: Language) -> Option<String> {
    if added.tabs.is_empty() {
        return None;
    }
    let tabs = added.tabs.iter().map(|tab| format!("`{tab}`")).collect::<Vec<_>>().join(", ");
    Some(match language {
        Language::Indonesian => format!(
            "Teks laporan sekarang juga bisa mengutip tab {tabs} dari workbook Anda, dan angkanya dicek terhadapnya. \\
             Angka yang tidak ada di tab mana pun dan tidak dihitung dari transaksi tidak dibuat: teks tidak memuatnya."
        ),
        _ => format!(
            "The report text can now also quote the tabs {tabs} of your workbooks, and its numbers are checked against them. \\
             A figure that is in none of the tabs and is not counted from the transactions is not made up: the text leaves it out."
        ),
    })
}

#[cfg(test)]
mod tests;
