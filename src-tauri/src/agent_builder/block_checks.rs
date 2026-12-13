//! Draft checks that make the builder read the summary tabs of the person's workbooks with
//! `excel-csv.extract_blocks` (`guides/sheet_reports.md`) instead of SQL.
//!
//! A tab made of blocks (a header that comes back for every store, or tables side by side) read
//! through `excel-csv.read` and `duckdb.query` made models write SQL that found no block, joined
//! the wrong rows or used a column the sheet does not have; where they did use the step, some
//! kept its facts out of the narrative, so the numbers of the deck came from elsewhere. The
//! structure of the attached workbooks says which sheets are blocks, so a draft that reads one
//! the old way is sent back with the step to write instead.

use serde_json::{json, Value as Json};

use super::file_structure::ExampleFileInfo;
use super::language::Language;
use super::sql_checks::{pii_checked, read_paths};

const READ_STEP: &str = "excel-csv.read";
/// Written after the block names the app puts in a prompt itself (the blocks the deck has a slide for).
pub(super) const DECK_NAMES_MARK: &str = "[deck blocks]";

/// The blocks steps the app adds for the tables of a deck ([`super::deck_tables`]): their facts go to the deck, not to a model.
fn is_deck_blocks(node: &Json) -> bool {
    node.get("id").and_then(Json::as_str).is_some_and(|id| id.starts_with("deck_blocks_"))
}

const BLOCKS_STEP: &str = "excel-csv.extract_blocks";

fn is_model(node: &Json) -> bool {
    matches!(node.get("type").and_then(Json::as_str), Some("llm" | "agent"))
}

/// The problem to send back when a draft reads a sheet made of blocks with `excel-csv.read`
/// (and so with SQL); `None` otherwise, also when this app's graphrt or catalog has no
/// `extract_blocks` step or no attached workbook has such a sheet.
pub(super) fn block_sheet_read_as_a_table(flow_yaml: &str, files: &[ExampleFileInfo]) -> Option<String> {
    if !super::report_job::block_extract_available() {
        return None;
    }
    let block_sheets: Vec<(&str, &str)> = files
        .iter()
        .flat_map(|file| &file.extract_sheets)
        .map(|sheet| (sheet.sheet.as_str(), sheet.name_from.as_str()))
        .collect();
    if block_sheets.is_empty() {
        return None;
    }
    let document: Json = serde_saphyr::from_str(flow_yaml).ok()?;
    let nodes = document.pointer("/graph/nodes")?.as_array()?;
    let mut problems = Vec::new();
    for node in nodes.iter().filter(|node| node.get("type").and_then(Json::as_str) == Some(READ_STEP)) {
        let id = node.get("id").and_then(Json::as_str).unwrap_or("?");
        let Some(sheet) = node.get("sheet").and_then(Json::as_str).map(str::trim) else { continue };
        let Some((_, name_from)) = block_sheets.iter().find(|(name, _)| *name == sheet) else { continue };
        let input = node.get("input").and_then(Json::as_str).unwrap_or("uploads/{{#start.<input>#}}");
        problems.push(format!(
            "step `{id}` reads the sheet \"{sheet}\" with `excel-csv.read`, but that sheet is made of blocks (its \
             structure line says BLOCK LAYOUT): a model's SQL on it found no block or the wrong rows. Make `{id}` \
             `type: {BLOCKS_STEP}` with `input: \"{input}\"`, `sheet: \"{sheet}\"`, `name_from: {name_from}` and \
             `digest: true` (no `header_row`, `max_rows` or SQL), drop its table from every `duckdb.query`, and \
             read its facts in the narrative step: `{{{{#{id}.data.digest#}}}}` in the message and \
             `grounding.facts: [[{id}, data, facts]]`, with a `text-check` of `text: [{id}, data]` before it"
        ));
    }
    (!problems.is_empty()).then(|| problems.join("; "))
}

/// The problem to send back when an `excel-csv.extract_blocks` step's facts do not reach a model
/// step (a draft that reads the tab and then writes the report from other numbers) or a model
/// step reads them without grounding that lists them; `None` otherwise, also when the draft has
/// no model step.
pub(super) fn block_facts_not_in_the_narrative(flow_yaml: &str) -> Option<String> {
    let document: Json = serde_saphyr::from_str(flow_yaml).ok()?;
    let nodes = document.pointer("/graph/nodes")?.as_array()?;
    if !nodes.iter().any(is_model) {
        return None;
    }
    let mut problems = Vec::new();
    for step in nodes
        .iter()
        .filter(|node| node.get("type").and_then(Json::as_str) == Some(BLOCKS_STEP) && !is_deck_blocks(node))
    {
        let Some(id) = step.get("id").and_then(Json::as_str) else { continue };
        let mut readers = Vec::new();
        for model in nodes.iter().filter(|node| is_model(node)) {
            // What the model is told, not its grounding.
            let mut told = model.clone();
            if let Some(object) = told.as_object_mut() {
                object.remove("grounding");
            }
            if !read_paths(&told, id).is_empty() {
                readers.push(model);
            }
        }
        if readers.is_empty() {
            problems.push(format!(
                "the facts of `{id}` reach no model step: the report's numbers must come from it. Put \
                 `{{{{#{id}.data.digest#}}}}` (with `digest: true` on `{id}`) in the message of the `llm` step that \
                 writes about it and list `[{id}, data, facts]` in that step's `grounding.facts`"
            ));
            continue;
        }
        for model in readers {
            let mut told = model.clone();
            if let Some(object) = told.as_object_mut() {
                object.remove("grounding");
            }
            // The whole `data` of the step holds the names too.
            let lists_names = |other: &str| {
                read_paths(&told, other)
                    .iter()
                    .any(|path| path.len() <= 2 || path.get(2).map(String::as_str) == Some("names"))
            };
            // The app writes the names itself when the deck has a slide for some of the blocks only.
            let told_text = told.to_string().to_lowercase();
            let names_written = told_text.contains(DECK_NAMES_MARK);
            let names_read = lists_names(id) || names_written;
            let any_names = nodes
                .iter()
                .filter(|node| node.get("type").and_then(Json::as_str) == Some(BLOCKS_STEP))
                .filter_map(|node| node.get("id")?.as_str())
                .any(lists_names);
            if !names_read && !any_names {
                let model_id = model.get("id").and_then(Json::as_str).unwrap_or("?");
                problems.push(format!(
                    "the model step `{model_id}` reads the blocks of `{id}` but never lists their names: add \
                     `{{{{#{id}.data.names#}}}}` to its message and tell it to write one entry for each name (every \
                     store, market or brand of the tab, none left out), quoting that block's key numbers, so the \
                     report covers the whole tab and not a sample"
                ));
            }
            let listed = model
                .pointer("/grounding/facts")
                .and_then(Json::as_array)
                .is_some_and(|facts| facts.iter().any(|selector| selector_reads(selector, id)));
            if !listed {
                let model_id = model.get("id").and_then(Json::as_str).unwrap_or("?");
                problems.push(format!(
                    "the model step `{model_id}` reads `{id}` but its `grounding.facts` does not list \
                     `[{id}, data, facts]`: add `grounding: {{ facts: [[{id}, data, facts]], check: numbers, \
                     on_fail: output }}` (several facts lists are fine) so its numbers are checked"
                ));
            }
        }
    }
    problems.extend(outputs_from_other_numbers(nodes));
    (!problems.is_empty()).then(|| problems.join("; "))
}

/// `flow_yaml` with the digest where a model step's message holds the whole `data` of a block
/// step (`{{#blocks.data#}}`), and `digest: true` on that step. The names stay with it: the
/// whole `data` held them, and a report covers every block of the tab.
///
/// The whole `data` is the sheet in every form it has (facts, rows, digest, names), so a model
/// step that wrote it took the sheet into its prompt several times over: a retest saw 57
/// thousand tokens in for one narrative call. The prompt wants `data.digest`; the names line the
/// app adds next ([`add_block_coverage`]) brings `data.names`, and `grounding.facts` reads the
/// facts without a prompt. The document is returned as it is when nothing changes.
pub(super) fn use_the_digest(flow_yaml: String) -> String {
    let Ok(Json::Object(mut document)) = serde_saphyr::from_str::<Json>(&flow_yaml) else { return flow_yaml };
    let Some(nodes) = document.get_mut("graph").and_then(|graph| graph.get_mut("nodes")).and_then(Json::as_array_mut)
    else {
        return flow_yaml;
    };
    let blocks: Vec<String> = nodes
        .iter()
        .filter(|node| node.get("type").and_then(Json::as_str) == Some(BLOCKS_STEP) && !is_deck_blocks(node))
        .filter_map(|node| node.get("id").and_then(Json::as_str).map(str::to_owned))
        .collect();
    if blocks.is_empty() {
        return flow_yaml;
    }
    let mut mended: Vec<String> = Vec::new();
    for model in nodes.iter_mut().filter(|node| is_model(node)) {
        let Some(messages) = model.get_mut("prompt_template").and_then(Json::as_array_mut) else { continue };
        for message in messages {
            let Some(text) = message.get("text").and_then(Json::as_str) else { continue };
            let mut rewritten = text.to_owned();
            for id in &blocks {
                let whole = format!("{{{{#{id}.data#}}}}");
                // The app's own line that lists the names ends in the reference; an earlier round
                // of the whole-response tidy turned it into the whole `data` (it no longer does).
                let names_line = |before: &str| {
                    let line = before.rsplit('\n').next().unwrap_or_default().to_lowercase();
                    line.contains("these names") || line.contains("nama ini")
                };
                while let Some(at) = rewritten.find(&whole) {
                    let reads = if names_line(&rewritten[..at]) {
                        format!("{{{{#{id}.data.names#}}}}")
                    } else {
                        format!("{{{{#{id}.data.names#}}}} {{{{#{id}.data.digest#}}}}")
                    };
                    rewritten.replace_range(at..at + whole.len(), &reads);
                    mended.push(id.clone());
                }
            }
            if rewritten != text {
                message["text"] = json!(rewritten);
            }
        }
    }
    if mended.is_empty() {
        return flow_yaml;
    }
    for node in nodes.iter_mut() {
        let id = node.get("id").and_then(Json::as_str).unwrap_or_default();
        if mended.iter().any(|mended| mended == id) {
            node["digest"] = json!(true);
        }
    }
    match serde_saphyr::to_string(&Json::Object(document)) {
        Ok(yaml) => {
            log::info!("{} model step message(s) now read a sheet's digest, not its whole data", mended.len());
            yaml
        }
        Err(error) => {
            log::warn!("could not write the document back after using the digest: {error}");
            flow_yaml
        }
    }
}

/// A model step the `end` outputs point at that reads none of the block steps while the draft has
/// some: the run's result (what the person reads, and the report's `summary` and `items`) then
/// holds numbers from elsewhere, or a sentence about the run, and the narrative of the tabs only
/// reaches the deck.
fn outputs_from_other_numbers(nodes: &[Json]) -> Vec<String> {
    let blocks: Vec<&str> = nodes
        .iter()
        .filter(|node| node.get("type").and_then(Json::as_str) == Some(BLOCKS_STEP) && !is_deck_blocks(node))
        .filter_map(|node| node.get("id")?.as_str())
        .collect();
    if blocks.is_empty() {
        return Vec::new();
    }
    let mut problems = Vec::new();
    let mut seen: Vec<&str> = Vec::new();
    for end in nodes.iter().filter(|node| node.get("type").and_then(Json::as_str) == Some("end")) {
        let Some(outputs) = end.get("outputs").and_then(Json::as_array) else { continue };
        for output in outputs {
            let Some(id) = output.pointer("/value_selector/0").and_then(Json::as_str) else { continue };
            let Some(model) = nodes.iter().find(|node| node.get("id").and_then(Json::as_str) == Some(id)) else {
                continue;
            };
            if model.get("type").and_then(Json::as_str) != Some("llm") || seen.contains(&id) {
                continue;
            }
            seen.push(id);
            let mut told = model.clone();
            if let Some(object) = told.as_object_mut() {
                object.remove("grounding");
            }
            if blocks.iter().all(|block| read_paths(&told, block).is_empty()) {
                problems.push(format!(
                    "the `end` outputs come from the model step `{id}`, which reads none of the block steps ({}): \
                     the run's result must be the report itself. Make the narrative step that reads \
                     `{{{{#{}.data.digest#}}}}` the one the `end` outputs point at (`summary` and `items` with the \
                     numbers), with `grounding.facts` listing its facts, and drop any separate \"run report\" step",
                    blocks.iter().map(|block| format!("`{block}`")).collect::<Vec<_>>().join(", "),
                    blocks[0]
                ));
            }
        }
    }
    problems
}

/// Whether a grounding selector (`[step, data, facts]`) points into step `id`'s output.
fn selector_reads(selector: &Json, id: &str) -> bool {
    selector.as_array().and_then(|path| path.first()).and_then(Json::as_str) == Some(id)
}

/// The app's line, in the language of the job: no example of what the numbers are (a report on
/// stores has no "recipients"), and no English sentence inside an Indonesian prompt.
fn coverage_line(language: Language, names: &str) -> String {
    match language {
        Language::Indonesian => format!(
            "Tulis satu entri untuk setiap nama ini, sesuai urutan, tidak ada yang terlewat, dengan angka \
             utamanya seperti tertulis di fakta: {names}. Beri tiap entri judul berupa nama yang mudah dibaca (eja \
             labelnya: merek dan negara, bukan kode mentah). Jangan menyebut jumlah entri sebagai jumlah negara atau \
             segmen kecuali angkanya ada di fakta."
        ),
        _ => format!(
            "Write one entry for each of these names, in this order, none left out, with its key numbers as \
             written in the facts: {names}. Title each entry with a readable name (spell the label out: brand and \
             country, not the raw code). Never state the number of entries as a number of countries or segments \
             unless the facts give that number."
        ),
    }
}

/// Whether `written` (lowercased) already has the line, in either language, as a model that
/// copied it from the current document and shortened it wrote it, or in the model's own words:
/// "one section per country and one section per segment" already tells the step what to cover, and
/// "one entry for each of these names" next to it would narrow the report to the names of the tab.
fn has_coverage_line(written: &str) -> bool {
    let english = written.contains("one entry for each") && written.contains("none left out");
    let indonesian = written.contains("satu entri untuk setiap") && written.contains("tidak ada yang terlewat");
    english || indonesian || states_coverage_in_own_words(written)
}

/// "One entry/section/item/paragraph for each or per ..." (or the Indonesian), or "each/every/per
/// country/segment/brand/store/market" with "one" before it, in the instruction.
fn states_coverage_in_own_words(written: &str) -> bool {
    static OWN: std::sync::LazyLock<regex::Regex> = std::sync::LazyLock::new(|| {
        regex::Regex::new(
            r"\bone\s+(?:entry|section|item|paragraph|bullet|block)\s+(?:for|per|each)\b|\b(?:satu|sebuah)\s+(?:entri|bagian|butir|paragraf)\s+(?:untuk|per|tiap|setiap)\b",
        )
        .unwrap_or_else(|_| regex::Regex::new("$^").unwrap_or_else(|_| unreachable!()))
    });
    OWN.is_match(written)
}

/// `flow_yaml` with a line added to the last user message of each `llm` step that reads an
/// `excel-csv.extract_blocks` step without listing its names: "write one entry for each of
/// <names>, in order, none left out, with its key numbers". A model told to write a report "per
/// brand" took the brands of a transactions file and left the blocks of the summary tab out of its
/// text; the line is the same for every such step, so the app writes it, in the job's language.
/// It is added once per step: a line already there (the app's own from an earlier round, or the
/// model's rewording of it) counts as having it.
pub(super) fn add_block_coverage(flow_yaml: String, language: Language) -> String {
    let Ok(Json::Object(mut document)) = serde_saphyr::from_str::<Json>(&flow_yaml) else { return flow_yaml };
    let Some(nodes) = document.get_mut("graph").and_then(|graph| graph.get_mut("nodes")).and_then(Json::as_array_mut)
    else {
        return flow_yaml;
    };
    let blocks: Vec<String> = nodes
        .iter()
        .filter(|node| node.get("type").and_then(Json::as_str) == Some(BLOCKS_STEP) && !is_deck_blocks(node))
        .filter_map(|node| node.get("id").and_then(Json::as_str).map(str::to_owned))
        .collect();
    let mut added = 0;
    for model in nodes.iter_mut().filter(|node| node.get("type").and_then(Json::as_str) == Some("llm")) {
        let Some(messages) = model.get_mut("prompt_template").and_then(Json::as_array_mut) else { continue };
        let told = Json::Array(messages.clone());
        let reads: Vec<&String> = blocks.iter().filter(|id| !read_paths(&told, id).is_empty()).collect();
        // Only the first block step: its tab is the one the report is about, and one line is enough.
        let Some(first) = reads.first() else { continue };
        let names = format!("{{{{#{first}.data.names#}}}}");
        if reads
            .iter()
            .any(|id| read_paths(&told, id).iter().any(|path| path.get(2).map(String::as_str) == Some("names")))
        {
            continue;
        }
        // The app's own line, written before: `whole_response` turns its `names` into the whole
        // `data` on the next round, so the check above no longer sees it and it was added again.
        if has_coverage_line(&Json::Array(messages.clone()).to_string().to_lowercase()) {
            continue;
        }
        let line = coverage_line(language, &names);
        let last_user =
            messages.iter_mut().rev().find(|message| message.get("role").and_then(Json::as_str) == Some("user"));
        match last_user {
            Some(message) => {
                let text = message.get("text").and_then(Json::as_str).unwrap_or_default().trim_end().to_owned();
                message["text"] = json!(format!("{text}\n\n{line}"));
            }
            None => messages.push(json!({ "role": "user", "text": line })),
        }
        added += 1;
    }
    if added == 0 {
        return flow_yaml;
    }
    match serde_saphyr::to_string(&Json::Object(document)) {
        Ok(yaml) => {
            log::info!("{added} model step(s) now list the names of the blocks they read");
            yaml
        }
        Err(error) => {
            log::warn!("could not write the document back after adding block coverage: {error}");
            flow_yaml
        }
    }
}

/// Rewrites what `node` reads of `source.data` into what it reads of `check.fixed` (`{{#source.data.x#}}` and the
/// selector `[source, data, x]`).
fn read_fixed_rows(node: &mut Json, source: &str, check: &str) {
    match node {
        Json::String(text) => {
            let from = format!("{{{{#{source}.data");
            if text.contains(&from) {
                *text = text.replace(&from, &format!("{{{{#{check}.fixed"));
            }
        }
        Json::Array(items) => {
            let selector = matches!(items.as_slice(), [Json::String(first), Json::String(second), ..] if first == source && second == "data");
            if selector {
                items[0] = json!(check);
                items[1] = json!("fixed");
            } else {
                items.iter_mut().for_each(|item| read_fixed_rows(item, source, check));
            }
        }
        Json::Object(fields) => fields.values_mut().for_each(|item| read_fixed_rows(item, source, check)),
        _ => {}
    }
}

/// The rules of a check that leaves contacts out of what a model reads (`replace` writes nothing instead of a match).
/// `detect` finds emails and phone numbers with a leading `+`; the guard of a model step (`pii_guard: block`) also stops on
/// the local form of an Indonesian number, a long number (a card, a NIK) and a dotted NPWP, so the check leaves those out
/// too, with the same shapes: item 378's rerun 4 (uc03) kept "WA 0812-5550-0111" in a note and the step still stopped.
fn leave_out_rules() -> Json {
    json!([
        { "detect": "email", "replace": "" },
        { "detect": "phone", "replace": "" },
        { "name": "local_phone", "pattern": r"(?:\b0|\b62[ .\-]?)8[0-9]{1,2}(?:[ .\-]?[0-9]){7,10}\b", "replace": "" },
        { "name": "long_number", "pattern": r"[0-9](?:[ \-]?[0-9]){12,18}", "replace": "" },
        { "name": "npwp", "pattern": r"\b[0-9]{2}\.[0-9]{3}\.[0-9]{3}\.[0-9]-[0-9]{3}\.[0-9]{3}\b", "replace": "" },
    ])
}

/// Operations of a plugin that read the messages of an inbox or a chat: what comes back is what other people wrote.
const MESSAGE_OPERATIONS: &[&str] =
    &["read_message", "get_message", "list_messages", "fetch_message", "read_email", "get_email", "list_emails"];

/// Whether `node` reads messages people wrote (an `email.read_message` step): its text holds addresses and numbers.
fn is_message_read(node: &Json) -> bool {
    node.get("type")
        .and_then(Json::as_str)
        .and_then(|kind| kind.split_once('.'))
        .is_some_and(|(_, operation)| MESSAGE_OPERATIONS.contains(&operation))
}

/// Whether `node` is a check of the app that leaves emails and phone numbers out and goes on (`replace`, `on_fail:
/// output`), not one that stops the run.
pub(super) fn leaves_contacts_out(node: &Json) -> bool {
    node.get("type").and_then(Json::as_str) == Some("text-check")
        && node.get("on_fail").and_then(Json::as_str) == Some("output")
        && node
            .get("forbid")
            .and_then(Json::as_array)
            .is_some_and(|rules| rules.iter().any(|rule| rule.get("replace").is_some()))
}

/// The edges into `model` that come from `source` or from a step that runs after it, when `source` and `model` are in the
/// same scope (an edge between two scopes is refused) and no edge of them leaves the model's scope; empty otherwise. A check
/// put on those edges runs after the source and before the model on every path that has read the source.
fn edges_after_source(edges: &[Json], nodes: &[Json], source: &str, model: &str) -> Vec<usize> {
    let end = |edge: &Json, name: &str| edge.get(name).and_then(Json::as_str).map(str::to_owned);
    let parent = |id: &str| {
        nodes
            .iter()
            .find(|node| node.get("id").and_then(Json::as_str) == Some(id))
            .and_then(|node| node.get("parent").and_then(Json::as_str))
            .map(str::to_owned)
    };
    if parent(source) != parent(model) {
        return Vec::new();
    }
    let mut after: std::collections::BTreeSet<String> = std::collections::BTreeSet::from([source.to_owned()]);
    loop {
        let before = after.len();
        for edge in edges {
            if let (Some(from), Some(to)) = (end(edge, "source"), end(edge, "target")) {
                if after.contains(&from) {
                    after.insert(to);
                }
            }
        }
        if after.len() == before {
            break;
        }
    }
    let way_ins: Vec<usize> = edges
        .iter()
        .enumerate()
        .filter(|(_, edge)| end(edge, "target").as_deref() == Some(model))
        .map(|(i, _)| i)
        .collect();
    let from_after: Vec<usize> = way_ins
        .iter()
        .copied()
        .filter(|index| end(&edges[*index], "source").is_some_and(|from| after.contains(&from) && from != model))
        .collect();
    // Every way in must come from the source's side: another way in could reach the model before the source has run.
    if from_after.len() == way_ins.len() {
        from_after
    } else {
        Vec::new()
    }
}

/// `flow_yaml` with a `text-check` that leaves out emails and phone numbers (it does not stop the run) between each step that outputs
/// cells of the person's data (`duckdb.query`, `excel-csv.read`, `excel-csv.extract_blocks`) and
/// each model step that reads it without one: the check is always the same, models forgot it after
/// every other fix, and each missing one cost a repair round. Only a direct edge from the source to
/// the model step is rewired (source, check, model); anything else is left for the draft check.
pub(in crate::agent_builder) fn add_personal_data_checks(flow_yaml: String) -> String {
    let Ok(Json::Object(mut document)) = serde_saphyr::from_str::<Json>(&flow_yaml) else { return flow_yaml };
    let Some(graph) = document.get_mut("graph").and_then(Json::as_object_mut) else { return flow_yaml };
    let mut nodes: Vec<Json> = graph.get("nodes").and_then(Json::as_array).cloned().unwrap_or_default();
    let mut edges: Vec<Json> = graph.get("edges").and_then(Json::as_array).cloned().unwrap_or_default();
    // The owner's own files (the settings the app made from the request) are not the person's data: no check of them.
    let reads_cells = |node: &Json| {
        (matches!(node.get("type").and_then(Json::as_str), Some("duckdb.query" | READ_STEP | BLOCKS_STEP))
            || is_message_read(node))
            && !super::owner_data::is_owner_source(node)
    };
    let is_model = |node: &Json| {
        matches!(
            node.get("type").and_then(Json::as_str),
            Some("llm" | "agent" | "question-classifier" | "parameter-extractor")
        )
    };
    let edge_end = |edge: &Json, end: &str| edge.get(end).and_then(Json::as_str).map(str::to_owned);
    let mut added = 0;
    // The check an earlier build wrote leaves out fewer shapes than the guard of a model step stops on: it gets all of them.
    let rules = leave_out_rules();
    for node in nodes.iter_mut().filter(|node| leaves_contacts_out(node)) {
        if node.get("forbid") != Some(&rules) {
            node["forbid"] = rules.clone();
            added += 1;
        }
    }
    let sources: Vec<String> = nodes
        .iter()
        .filter(|node| reads_cells(node))
        .filter_map(|node| node.get("id").and_then(Json::as_str).map(str::to_owned))
        .collect();
    for source in sources {
        // The rows of a sheet read as a table: a check that leaves contact cells out protects a model only when the
        // model reads what the check hands on (`fixed`), so a model that reads the sheet's own rows is not covered by
        // it. Item 378's rerun 4 (uc03, uc10): a repair put the raw rows back into the prompt next to the check the
        // app had written, the check counted as there, and the model's input held a phone number and three emails.
        let raw_rows = nodes.iter().any(|node| {
            node.get("id").and_then(Json::as_str) == Some(source.as_str())
                && (node.get("type").and_then(Json::as_str) == Some(READ_STEP) || is_message_read(node))
        });
        let protecting: Vec<Json> =
            nodes.iter().filter(|node| !raw_rows || !leaves_contacts_out(node)).cloned().collect();
        let models: Vec<String> = nodes
            .iter()
            .filter(|node| is_model(node))
            .filter(|model| read_paths(model, &source).iter().any(|path| !pii_checked(&protecting, path)))
            .filter_map(|model| model.get("id").and_then(Json::as_str).map(str::to_owned))
            .collect();
        for model in models {
            let direct: Vec<usize> = edges
                .iter()
                .enumerate()
                .filter(|(_, edge)| {
                    edge_end(edge, "source").as_deref() == Some(source.as_str())
                        && edge_end(edge, "target").as_deref() == Some(model.as_str())
                        && edge.get("handle").is_none()
                })
                .map(|(index, _)| index)
                .collect();
            // A step between the source and the model (a check of the numbers, a rule): the check goes before the model,
            // on each way in that comes from the source's side of the graph (item 378's rerun 6 sent the same finding
            // back twice in uc10: the model left the `text-check` out with a `rule-check` between).
            let through: Vec<usize> = if direct.is_empty() && !raw_rows {
                edges_after_source(&edges, &nodes, &source, &model)
            } else {
                Vec::new()
            };
            if direct.is_empty() && !raw_rows && through.is_empty() {
                continue;
            }
            let check_id = format!("{source}_personal_data_check");
            // The rows of a sheet read as a table have their contact cells left out and the run goes on; the facts of
            // a query or of blocks keep the check that stops the run (the checks of the numbers read those steps).
            if !nodes.iter().any(|node| node.get("id").and_then(Json::as_str) == Some(check_id.as_str())) {
                let mut check = json!({
                    "id": check_id,
                    "type": "text-check",
                    "text": [source, "data"],
                    "title": if raw_rows { "Leave out emails and phone numbers before the AI reads the rows" } else { "Make sure no email or phone number is left" },
                    "forbid": if raw_rows {
                        leave_out_rules()
                    } else {
                        json!([{ "detect": "email" }, { "detect": "phone" }])
                    },
                    "on_fail": if raw_rows { "output" } else { "error" },
                });
                // A check of a step inside a loop is inside it too (an edge between two scopes is refused).
                if let Some(parent) = nodes
                    .iter()
                    .find(|node| node.get("id").and_then(Json::as_str) == Some(source.as_str()))
                    .and_then(|node| node.get("parent").cloned())
                {
                    check["parent"] = parent;
                }
                nodes.push(check);
                edges.push(json!({ "source": source, "target": check_id }));
            }
            for index in direct.iter() {
                edges[*index] = json!({ "source": check_id, "target": model });
            }
            if !through.is_empty() {
                for index in through.iter() {
                    let mut way_in = edges[*index].clone();
                    way_in["target"] = json!(check_id);
                    edges[*index] = way_in;
                }
                edges.push(json!({ "source": check_id, "target": model }));
            }
            // A model that read the rows with no edge from the sheet (a step between them) is still told to wait for the
            // check, when the two are in the same scope (an edge into a loop's body from outside it is refused).
            let parent_of = |id: &str| {
                nodes
                    .iter()
                    .find(|node| node.get("id").and_then(Json::as_str) == Some(id))
                    .and_then(|node| node.get("parent").and_then(Json::as_str))
                    .map(str::to_owned)
            };
            let waits = edges.iter().any(|edge| {
                edge_end(edge, "source").as_deref() == Some(check_id.as_str())
                    && edge_end(edge, "target").as_deref() == Some(model.as_str())
            });
            if raw_rows && !waits && parent_of(&check_id) == parent_of(&model) {
                edges.push(json!({ "source": check_id, "target": model }));
            }
            // The model reads the rows the check hands on (`fixed`: the same shape, no email or phone), so a contact
            // column of a sheet is left out and the run goes on (item 378, owner decision: it used to stop the run).
            if let Some(reader) = nodes
                .iter_mut()
                .filter(|_| raw_rows)
                .find(|node| node.get("id").and_then(Json::as_str) == Some(model.as_str()))
            {
                read_fixed_rows(reader, &source, &check_id);
            }
            added += 1;
        }
    }
    if added == 0 {
        return flow_yaml;
    }
    graph.insert("nodes".into(), Json::Array(nodes));
    graph.insert("edges".into(), Json::Array(edges));
    match serde_saphyr::to_string(&Json::Object(document)) {
        Ok(yaml) => {
            log::info!("{added} personal-data check(s) added before model steps that read the person's data");
            yaml
        }
        Err(error) => {
            log::warn!("could not write the document back after adding personal-data checks: {error}");
            flow_yaml
        }
    }
}

/// What a model step reads of the row a loop goes over (`{{#each.item.<field>#}}`, and the selector `[each, item,
/// <field>]`) becomes what it reads of `check.fixed`.
fn read_fixed_field(node: &mut Json, each: &str, field: &str, check: &str) {
    match node {
        Json::String(text) => {
            let from = format!("{{{{#{each}.item.{field}#}}}}");
            if text.contains(&from) {
                *text = text.replace(&from, &format!("{{{{#{check}.fixed#}}}}"));
            }
        }
        Json::Array(items) => {
            let selector = matches!(items.as_slice(), [Json::String(first), Json::String(second), Json::String(third)] if first == each && second == "item" && third == field);
            if selector {
                *items = vec![json!(check), json!("fixed")];
            } else {
                items.iter_mut().for_each(|item| read_fixed_field(item, each, field, check));
            }
        }
        Json::Object(fields) => fields.values_mut().for_each(|item| read_fixed_field(item, each, field, check)),
        _ => {}
    }
}

/// `flow_yaml` with a check that leaves emails and phone numbers out of each field of a row that a model step inside a
/// loop reads, when the loop goes over the rows of a sheet or file the app read (`excel-csv.read`): the model reads the
/// field the check hands on (`fixed`), and the steps that send keep reading the row itself (the address a reply goes to
/// is not the model's to see). The check is a step of the loop, after its start and before the model step.
///
/// Item 378's rerun 4, uc04: the agent went over the rows of the inbox and the model read `{{#each.item.from#}}`: the
/// trial stopped on "the model input holds 1 personal value(s): 1 email", before anything was read of the email itself.
pub(in crate::agent_builder) fn add_item_personal_data_checks(flow_yaml: String) -> String {
    let Ok(Json::Object(mut document)) = serde_saphyr::from_str::<Json>(&flow_yaml) else { return flow_yaml };
    let Some(graph) = document.get_mut("graph").and_then(Json::as_object_mut) else { return flow_yaml };
    let mut nodes: Vec<Json> = graph.get("nodes").and_then(Json::as_array).cloned().unwrap_or_default();
    let mut edges: Vec<Json> = graph.get("edges").and_then(Json::as_array).cloned().unwrap_or_default();
    let id_of = |node: &Json| node.get("id").and_then(Json::as_str).map(str::to_owned);
    let kind_of = |node: &Json| node.get("type").and_then(Json::as_str).map(str::to_owned);
    let model_kinds = ["llm", "agent", "question-classifier", "parameter-extractor"];
    // The loops over the rows of a sheet the app read.
    let loops: Vec<String> = nodes
        .iter()
        .filter(|node| kind_of(node).as_deref() == Some("iteration"))
        .filter(|node| {
            let selector: Vec<&str> = node
                .get("iterator_selector")
                .and_then(Json::as_array)
                .map(|parts| parts.iter().filter_map(Json::as_str).collect())
                .unwrap_or_default();
            matches!(selector.as_slice(), [read, "data", "rows"]
                if nodes.iter().any(|candidate| id_of(candidate).as_deref() == Some(*read) && kind_of(candidate).as_deref() == Some(READ_STEP)))
        })
        .filter_map(id_of)
        .collect();
    let mut added = 0;
    for each in loops {
        let Some(start) = nodes
            .iter()
            .find(|node| {
                kind_of(node).as_deref() == Some("iteration-start")
                    && node.get("parent").and_then(Json::as_str) == Some(each.as_str())
            })
            .and_then(id_of)
        else {
            continue;
        };
        let models: Vec<String> = nodes
            .iter()
            .filter(|node| {
                kind_of(node).is_some_and(|kind| model_kinds.contains(&kind.as_str()))
                    && node.get("parent").and_then(Json::as_str) == Some(each.as_str())
            })
            .filter_map(id_of)
            .collect();
        for model in models {
            let Some(model_node) = nodes.iter().find(|node| id_of(node).as_deref() == Some(model.as_str())) else {
                continue;
            };
            let mut fields: Vec<String> = Vec::new();
            for path in read_paths(model_node, &each) {
                if let [_, item, field, ..] = path.as_slice() {
                    if item == "item" && !field.is_empty() && !fields.contains(field) {
                        fields.push(field.clone());
                    }
                }
            }
            for field in fields {
                let safe: String =
                    field.chars().map(|c| if c.is_alphanumeric() { c.to_ascii_lowercase() } else { '_' }).collect();
                let check_id = format!("{each}_{safe}_personal_data_check");
                if !nodes.iter().any(|node| id_of(node).as_deref() == Some(check_id.as_str())) {
                    nodes.push(json!({
                        "id": check_id,
                        "type": "text-check",
                        "title": "Leave out emails and phone numbers before the AI reads the row",
                        "parent": each,
                        "text": [each, "item", field],
                        "forbid": leave_out_rules(),
                        "on_fail": "output",
                    }));
                    edges.push(json!({ "source": start, "target": check_id }));
                }
                edges.push(json!({ "source": check_id, "target": model }));
                if let Some(reader) = nodes.iter_mut().find(|node| id_of(node).as_deref() == Some(model.as_str())) {
                    read_fixed_field(reader, &each, &field, &check_id);
                }
                added += 1;
            }
        }
    }
    if added == 0 {
        return flow_yaml;
    }
    edges.dedup();
    graph.insert("nodes".into(), Json::Array(nodes));
    graph.insert("edges".into(), Json::Array(edges));
    match serde_saphyr::to_string(&Json::Object(document)) {
        Ok(yaml) => {
            log::info!("{added} personal-data check(s) added for the fields of rows that a model inside a loop reads");
            yaml
        }
        Err(error) => {
            log::warn!("could not write the document back after adding row checks: {error}");
            flow_yaml
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::agent_builder::file_structure::ExtractSheet;
    use std::sync::Arc;

    fn files() -> Vec<ExampleFileInfo> {
        vec![ExampleFileInfo {
            name: "detail.xlsx".into(),
            extract_sheets: vec![ExtractSheet { sheet: "Summary".into(), name_from: "first_value".into() }],
            ..ExampleFileInfo::default()
        }]
    }

    fn draft(read: &str, model: &str) -> String {
        format!("graph:\n  nodes:\n    - id: start\n      type: start\n{read}{model}")
    }

    const OLD_READ: &str =
        "    - { id: sum, type: excel-csv.read, input: \"uploads/{{#start.book#}}\", sheet: Summary }\n";
    const NEW_READ: &str = "    - { id: sum, type: excel-csv.extract_blocks, input: \"uploads/{{#start.book#}}\", sheet: Summary, digest: true }\n";
    const READING_MODEL: &str = "    - id: write\n      type: llm\n      prompt_template:\n        - { role: user, text: \"{{#sum.data.names#}} {{#sum.data.digest#}}\" }\n      grounding: { facts: [[sum, data, facts]], check: numbers }\n";

    #[tokio::test]
    async fn a_block_sheet_read_with_excel_csv_read_is_sent_back_with_the_step_to_write() {
        let _lock = crate::plugins::tests::ACTIVE_SNAPSHOT_LOCK.lock().await;
        crate::plugins::active::publish_catalog(Some(Arc::new(crate::plugins::tests::report_catalog())));
        let old = block_sheet_read_as_a_table(&draft(OLD_READ, ""), &files());
        let new = block_sheet_read_as_a_table(&draft(NEW_READ, ""), &files());
        let other_sheet = block_sheet_read_as_a_table(&draft(&OLD_READ.replace("Summary", "Flat"), ""), &files());
        let no_blocks = block_sheet_read_as_a_table(&draft(OLD_READ, ""), &[]);
        crate::plugins::active::publish_catalog(None);
        let without_catalog = block_sheet_read_as_a_table(&draft(OLD_READ, ""), &files());

        let old = old.unwrap();
        assert!(old.contains("step `sum` reads the sheet \"Summary\" with `excel-csv.read`"), "{old}");
        assert!(old.contains("`name_from: first_value`") && old.contains("[[sum, data, facts]]"), "{old}");
        assert!(old.contains("input: \"uploads/{{#start.book#}}\""), "{old}");
        assert_eq!((new, other_sheet, no_blocks, without_catalog), (None, None, None, None));
    }

    #[test]
    fn the_example_of_the_guide_passes_the_checks_it_describes() {
        let guide = include_str!("guides/sheet_reports.md");
        let yaml = guide.split("```yaml\n").nth(1).and_then(|rest| rest.split("```").next()).unwrap();
        let nodes: String = yaml.lines().map(|line| format!("    {line}\n")).collect();
        let flow = format!("graph:\n  nodes:\n    - id: start\n      type: start\n{nodes}");
        assert_eq!(block_facts_not_in_the_narrative(&flow), None);
        assert_eq!(super::super::sql_checks::facts_without_pii_check(&flow), None);
        let document: Json = serde_saphyr::from_str(&flow).unwrap();
        assert_eq!(document.pointer("/graph/nodes").and_then(Json::as_array).map(Vec::len), Some(7));
    }

    #[test]
    fn the_settings_of_the_owner_get_no_check_and_the_rows_of_the_person_still_do() {
        let flow = |path: &str| {
            format!(
                "graph:\n  nodes:\n    - id: start\n      type: start\n    - id: app_settings\n      type: duckdb.query\n      tables:\n        t:\n          path: {path}\n      sql: SELECT 1\n    - id: write\n      type: llm\n      prompt_template:\n        - {{ role: user, text: \"{{{{#app_settings.data.value.limit#}}}}\" }}\n  edges:\n    - {{ source: start, target: app_settings }}\n    - {{ source: app_settings, target: write }}\n"
            )
        };
        let owner = flow("config/settings.csv");
        assert_eq!(add_personal_data_checks(owner.clone()), owner);
        let person = add_personal_data_checks(flow("uploads/stock.csv"));
        assert!(person.contains("app_settings_personal_data_check"), "{person}");
    }

    #[test]
    fn a_missing_personal_data_check_is_added_between_the_step_and_the_model() {
        let flow = format!(
            "{}  edges:\n    - {{ source: start, target: sum }}\n    - {{ source: sum, target: write }}\n",
            draft(NEW_READ, READING_MODEL)
        );
        assert!(super::super::sql_checks::facts_without_pii_check(&flow).is_some());
        let mended = add_personal_data_checks(flow.clone());
        assert_eq!(super::super::sql_checks::facts_without_pii_check(&mended), None, "{mended}");
        let document: Json = serde_saphyr::from_str(&mended).unwrap();
        let edges: Vec<(String, String)> = document["graph"]["edges"]
            .as_array()
            .unwrap()
            .iter()
            .map(|edge| (edge["source"].as_str().unwrap().to_owned(), edge["target"].as_str().unwrap().to_owned()))
            .collect();
        assert!(edges.contains(&("sum".into(), "sum_personal_data_check".into())), "{edges:?}");
        assert!(edges.contains(&("sum_personal_data_check".into(), "write".into())), "{edges:?}");
        assert!(!edges.contains(&("sum".into(), "write".into())), "{edges:?}");
        // The facts of blocks keep the check that stops the run, read as before.
        let check = document["graph"]["nodes"]
            .as_array()
            .unwrap()
            .iter()
            .find(|n| n["id"] == "sum_personal_data_check")
            .unwrap();
        assert_eq!(check["on_fail"], "error", "{check}");
        assert!(mended.contains("{{#sum.data.names#}}"), "{mended}");
        // Nothing to add twice, and a step with no direct edge is left to the draft check.
        assert_eq!(add_personal_data_checks(mended.clone()), mended);
        let unwired = draft(NEW_READ, READING_MODEL);
        assert_eq!(add_personal_data_checks(unwired.clone()), unwired);
    }

    /// Item 378's rerun 6 (uc10): a `rule-check` between the facts and the model, so no edge from the facts to the model, and the
    /// finding went back to the model twice. The check goes before the model, on the way in that comes after the facts.
    #[test]
    fn a_model_that_reads_the_facts_after_another_step_gets_the_check_before_it() {
        let gate = "    - { id: gate, type: template-transform, template: x }\n";
        let edges = |extra: &str| {
            format!(
                "{}  edges:\n    - {{ source: start, target: sum }}\n    - {{ source: sum, target: gate }}\n    - {{ source: gate, target: write }}\n{extra}",
                draft(NEW_READ, &format!("{gate}{READING_MODEL}"))
            )
        };
        let flow = edges("");
        let mended = add_personal_data_checks(flow.clone());
        assert_eq!(super::super::sql_checks::facts_without_pii_check(&mended), None, "{mended}");
        let document: Json = serde_saphyr::from_str(&mended).unwrap();
        let ways: Vec<(String, String)> = document["graph"]["edges"]
            .as_array()
            .unwrap()
            .iter()
            .map(|edge| (edge["source"].as_str().unwrap().to_owned(), edge["target"].as_str().unwrap().to_owned()))
            .collect();
        assert!(ways.contains(&("gate".into(), "sum_personal_data_check".into())), "{ways:?}");
        assert!(ways.contains(&("sum_personal_data_check".into(), "write".into())), "{ways:?}");
        assert!(!ways.contains(&("gate".into(), "write".into())), "{ways:?}");
        assert_eq!(add_personal_data_checks(mended.clone()), mended, "once is enough");
        // Another way into the model, from a step that does not come after the facts: the model may run before them.
        let another_way = edges("    - { source: start, target: write }\n");
        assert_eq!(add_personal_data_checks(another_way.clone()), another_way);
    }

    /// Item 378's rerun of uc10: the model read the supplier sheet (a contact column "Email pesan") and the app's check
    /// stopped the run. Without the check, the app now adds one that leaves the addresses out and the run goes on.
    #[test]
    fn a_sheet_with_a_contact_column_is_read_with_the_addresses_left_out_not_stopped() {
        let flow = include_str!("brief_check/fixtures/item378-rerun3-uc10-flow.yaml");
        let mut document: Json = serde_saphyr::from_str(flow).unwrap();
        let graph = document["graph"].as_object_mut().unwrap();
        let is_check = |id: &str| id.ends_with("_personal_data_check");
        graph["nodes"].as_array_mut().unwrap().retain(|n| !is_check(n["id"].as_str().unwrap_or_default()));
        graph["edges"].as_array_mut().unwrap().retain(|e| {
            !is_check(e["source"].as_str().unwrap_or_default()) && !is_check(e["target"].as_str().unwrap_or_default())
        });
        graph["edges"].as_array_mut().unwrap().push(json!({ "source": "baca_supplier", "target": "susun_pesan" }));
        let bare = serde_saphyr::to_string(&document).unwrap();
        let mended = add_personal_data_checks(bare);
        assert!(mended.contains("baca_supplier_personal_data_check"), "{mended}");
        let after: Json = serde_saphyr::from_str(&mended).unwrap();
        let supplier = after["graph"]["nodes"]
            .as_array()
            .unwrap()
            .iter()
            .find(|n| n["id"] == "baca_supplier_personal_data_check")
            .unwrap();
        assert_eq!(supplier["on_fail"], "output");
        // graphrt reads the check the app writes (no plugin needed for it).
        let check = serde_json::to_value(supplier).unwrap();
        let small = json!({ "version": "1", "name": "t", "graph": {
            "nodes": [
                { "id": "start", "type": "start", "variables": [{ "variable": "x", "type": "text-input", "required": false }] },
                { "id": "c", "type": "text-check", "text": ["start", "x"], "forbid": check["forbid"], "on_fail": "output" },
                { "id": "end", "type": "end", "outputs": [{ "variable": "x", "value_selector": ["c", "fixed"] }] },
            ],
            "edges": [{ "source": "start", "target": "c" }, { "source": "c", "target": "end" }],
        }});
        crate::flow::compile_draft(&serde_saphyr::to_string(&small).unwrap()).expect("graphrt reads `replace`");
        let writer = after["graph"]["nodes"].as_array().unwrap().iter().find(|n| n["id"] == "susun_pesan").unwrap();
        assert!(!writer.to_string().contains("\"baca_supplier\""), "no raw rows reach the model: {writer}");
    }

    /// The words of the app's line that must never be left behind by a rewrite: the old line
    /// named "recipients, conversions, sales" in a report that had none.
    const OLD_EXAMPLE_WORDS: &str = "recipients, conversions";

    #[test]
    fn a_model_step_reading_blocks_is_told_to_cover_every_name() {
        let english = Language::English;
        let whole = READING_MODEL.replace("{{#sum.data.names#}} {{#sum.data.digest#}}", "{{#sum.data#}}");
        let flow = draft(NEW_READ, &whole);
        let mended = add_block_coverage(flow.clone(), english);
        assert!(
            mended.contains("Write one entry for each of these names") && mended.contains("{{#sum.data.names#}}"),
            "{mended}"
        );
        assert!(!mended.contains(OLD_EXAMPLE_WORDS), "{mended}");
        // Already listing the names, or not reading blocks: untouched; and it stays untouched once mended.
        assert_eq!(add_block_coverage(draft(NEW_READ, READING_MODEL), english), draft(NEW_READ, READING_MODEL));
        assert_eq!(add_block_coverage(mended.clone(), english), mended);
        // The next round: the whole-response tidy turns the line's `names` into the whole `data`,
        // and the line must not be added a second and a third time.
        let rewritten = crate::agent_builder::whole_response::read_whole_responses(mended.clone());
        assert_eq!(add_block_coverage(rewritten.clone(), english), rewritten);
        assert_eq!(rewritten.matches("Write one entry for each of these names").count(), 1, "{rewritten}");
        let unrelated = draft(
            NEW_READ,
            "    - id: w\n      type: llm\n      prompt_template:\n        - { role: user, text: hi }\n",
        );
        assert_eq!(add_block_coverage(unrelated.clone(), english), unrelated);
    }

    #[test]
    fn the_line_is_in_the_language_of_the_job_and_is_never_written_twice_over_rounds() {
        let whole = READING_MODEL.replace("{{#sum.data.names#}} {{#sum.data.digest#}}", "{{#sum.data#}}");
        let flow = draft(NEW_READ, &whole);
        let indonesian = add_block_coverage(flow.clone(), Language::Indonesian);
        assert!(indonesian.contains("Tulis satu entri untuk setiap nama ini"), "{indonesian}");
        assert!(!indonesian.contains("Write one entry") && !indonesian.contains(OLD_EXAMPLE_WORDS), "{indonesian}");
        // A build and then three revisions (each one re-tidies the document): still one line.
        let mut document = indonesian.clone();
        for _ in 0..3 {
            document = crate::agent_builder::whole_response::read_whole_responses(document);
            document = add_block_coverage(document, Language::Indonesian);
            // A revision in English over an Indonesian agent does not add a second, English line.
            document = add_block_coverage(document, Language::English);
        }
        assert_eq!(document.matches("setiap nama ini").count(), 1, "{document}");
        assert!(!document.contains("Write one entry"), "{document}");
        // A model that copied the old wording of the line into a revision keeps it as the one line.
        let old_wording = flow.replace(
            "{{#sum.data#}}",
            "Write one entry for each of these names, in this order, none left out, with the key numbers of its block: {{#sum.data#}}",
        );
        assert_eq!(add_block_coverage(old_wording.clone(), Language::English), old_wording);
    }

    #[test]
    fn a_step_that_already_says_what_to_cover_in_its_own_words_gets_no_second_line() {
        let own = READING_MODEL.replace("{{#sum.data.names#}} {{#sum.data.digest#}}", "{{#sum.data#}}");
        let flow = draft(NEW_READ, &own);
        let with_own_words =
            flow.replace("{{#sum.data#}}", "Write one section per country and one section per segment. {{#sum.data#}}");
        assert_ne!(with_own_words, flow);
        assert_eq!(add_block_coverage(with_own_words.clone(), Language::English), with_own_words);
        let indonesian = flow.replace("{{#sum.data#}}", "Tulis satu bagian untuk setiap negara. {{#sum.data#}}");
        assert_eq!(add_block_coverage(indonesian.clone(), Language::Indonesian), indonesian);
    }

    #[test]
    fn the_end_outputs_must_come_from_a_step_that_reads_the_blocks() {
        let report = "    - id: report\n      type: llm\n      prompt_template:\n        - { role: user, text: \"{{#start.month#}}\" }\n";
        let end = |from: &str| {
            format!("    - id: end\n      type: end\n      outputs:\n        - {{ variable: summary, value_selector: [{from}, text] }}\n")
        };
        let both = format!("{NEW_READ}{READING_MODEL}{report}{}", end("report"));
        let problem = block_facts_not_in_the_narrative(&draft("", &both)).unwrap();
        assert!(problem.contains("the `end` outputs come from the model step `report`"), "{problem}");
        let right = format!("{NEW_READ}{READING_MODEL}{report}{}", end("write"));
        assert_eq!(block_facts_not_in_the_narrative(&draft("", &right)), None);
        let no_blocks = format!("{report}{}", end("report"));
        assert_eq!(block_facts_not_in_the_narrative(&draft("", &no_blocks)), None);
    }

    #[test]
    fn extract_blocks_facts_must_reach_a_grounded_model_step() {
        assert_eq!(block_facts_not_in_the_narrative(&draft(NEW_READ, READING_MODEL)), None);
        assert_eq!(block_facts_not_in_the_narrative(&draft(NEW_READ, "")), None, "no model step, nothing to ground");
        let elsewhere = "    - id: write\n      type: llm\n      prompt_template:\n        - { role: user, text: \"{{#start.month#}}\" }\n";
        let unread = block_facts_not_in_the_narrative(&draft(NEW_READ, elsewhere)).unwrap();
        assert!(unread.contains("the facts of `sum` reach no model step"), "{unread}");
        // Grounding alone is not reading it.
        let only_grounding = format!("{elsewhere}      grounding: {{ facts: [[sum, data, facts]], check: numbers }}\n");
        assert!(block_facts_not_in_the_narrative(&draft(NEW_READ, &only_grounding)).is_some());
        let no_names = READING_MODEL.replace("{{#sum.data.names#}} ", "");
        let problem = block_facts_not_in_the_narrative(&draft(NEW_READ, &no_names)).unwrap();
        assert!(problem.contains("never lists their names") && problem.contains("{{#sum.data.names#}}"), "{problem}");
        let whole = READING_MODEL.replace("{{#sum.data.names#}} {{#sum.data.digest#}}", "{{#sum.data#}}");
        assert_eq!(block_facts_not_in_the_narrative(&draft(NEW_READ, &whole)), None, "the whole data holds the names");
        let ungrounded = READING_MODEL.replace("[[sum, data, facts]]", "[[other, data, value]]");
        let problem = block_facts_not_in_the_narrative(&draft(NEW_READ, &ungrounded)).unwrap();
        assert!(problem.contains("`write` reads `sum` but its `grounding.facts` does not list"), "{problem}");
    }

    #[test]
    fn a_message_with_the_whole_data_of_a_sheet_reads_its_digest_instead() {
        let whole =
            READING_MODEL.replace("{{#sum.data.names#}} {{#sum.data.digest#}}", "A {{#sum.data#}} B {{#sum.data#}}");
        let read = NEW_READ.replace(", digest: true", "");

        let mended = use_the_digest(draft(&read, &whole));

        assert!(!mended.contains("{{#sum.data#}}"), "{mended}");
        assert_eq!(mended.matches("{{#sum.data.digest#}}").count(), 2, "{mended}");
        assert_eq!(mended.matches("{{#sum.data.names#}}").count(), 2, "{mended}");
        assert!(mended.contains("digest: true"), "the step makes the digest: {mended}");
        // The line that lists the names follows, so the report still covers every block.
        let covered = add_block_coverage(mended.clone(), Language::English);
        assert!(covered.contains("{{#sum.data.names#}}"), "{covered}");
        // Already reading the digest, or a path below it: untouched.
        assert_eq!(use_the_digest(draft(NEW_READ, READING_MODEL)), draft(NEW_READ, READING_MODEL));
        let one_value = READING_MODEL.replace("{{#sum.data.names#}}", "{{#sum.data.facts.0.rows.0#}}");
        assert_eq!(use_the_digest(draft(NEW_READ, &one_value)), draft(NEW_READ, &one_value));
    }
}
