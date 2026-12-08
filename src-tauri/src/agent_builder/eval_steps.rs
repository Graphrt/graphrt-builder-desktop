//! The two files a report can leave behind: a QC report of its checks, and an evaluation of its narrative
//! against a text the person has written themselves.
//!
//! The reference report compared the model's narrative with the CRM lead's own (which numbers both state, which
//! only one does, how long each is) and wrote the checks of each run to a file. The twelfth retest's builder did
//! neither, and the person who asked to "see which checks run" only got a sentence in the chat. Both are done
//! here by the app, without a model call of its own and without a question, when the builder, which read the
//! brief, says the person asked for them (`Extra files:` line of its reply, [`ExtraFiles`]; no word list):
//!
//! - **QC report**: a `text-compare.render_report` step and a `local-files.write_file` step before the end,
//!   with the rules of every `rule-check`, their flags and the numbers the narrative states that its facts do not
//!   hold, saved as `reports/qc-<month>.md`.
//! - **Evaluation**: a start input for the reference narrative (a Markdown file with a `## heading` per entry), a
//!   `text-check` for contact data, a `text-compare.compare` of the narrative step's entries against it and the
//!   Markdown saved as `reports/evaluation-<month>.md`. The rubric is the writing rules the narrative step already
//!   has (`revise.checks.forbid`).
//!
//! Only narrative text and aggregate facts reach these steps: the comparison never reads a data file, and the
//! reference is checked for emails and phone numbers before it is used. Nothing is added when the catalog has no
//! `text-compare` or `local-files`, or when the flow has nothing to report on (no `rule-check`, no narrative).
//! The reference narrative and the rubric are the person's files, never code.

use serde_json::{json, Value as Json};

use super::extract::ExtraFiles;
use super::language::Language;

const TEXT: &str = include_str!("evaluation_text.md");

const RENDER: &str = "text-compare.render_report";
const COMPARE: &str = "text-compare.compare";
const WRITE: &str = "local-files.write_file";
const READ: &str = "local-files.read_file";

pub(super) const QC_STEP: &str = "qc_report";
pub(super) const SAVE_QC_STEP: &str = "save_qc_report";
pub(super) const EVALUATE_STEP: &str = "evaluate_narrative";
pub(super) const SAVE_EVALUATION_STEP: &str = "save_evaluation";
const REFERENCE_INPUT: &str = "reference_narrative";

fn catalog_has(kind: &str) -> bool {
    crate::plugins::catalog_config_schema(kind).is_some()
}

fn type_of(node: &Json) -> &str {
    node.get("type").and_then(Json::as_str).unwrap_or_default()
}

fn id_of(node: &Json) -> &str {
    node.get("id").and_then(Json::as_str).unwrap_or_default()
}

/// The name of the start input that holds the month of the report, if there is one.
fn month_input(nodes: &[Json]) -> Option<String> {
    nodes.iter().filter(|node| type_of(node) == "start").find_map(|start| {
        start.get("variables")?.as_array()?.iter().find_map(|variable| {
            let name = variable.get("variable")?.as_str()?;
            let lowered = name.to_lowercase();
            ["month", "bulan", "period", "periode"].iter().any(|word| lowered.contains(word)).then(|| name.to_owned())
        })
    })
}

/// The file name of a saved report: `reports/<prefix>-<month>.md`, the month of the run when the flow has one.
fn file_of(prefix: &str, month: Option<&str>) -> String {
    match month {
        Some(name) => format!("reports/{prefix}-{{{{#start.{name}#}}}}.md"),
        None => format!("reports/{prefix}.md"),
    }
}

/// The rules of every `rule-check`, as lines of the report: what the check is and what it does on failing.
fn rule_lines(nodes: &[Json]) -> Vec<String> {
    nodes
        .iter()
        .filter(|node| type_of(node) == "rule-check")
        .flat_map(|check| check.get("rules").and_then(Json::as_array).into_iter().flatten())
        .filter_map(|rule| {
            let name = rule.get("id")?.as_str()?.replace(['_', '-'], " ");
            let severity = rule.get("severity").and_then(Json::as_str).unwrap_or("error");
            let each = if rule.get("for_each").is_some() { ", for each entry" } else { "" };
            Some(format!("{name} ({severity}{each})"))
        })
        .collect()
}

/// The narrative step and its list of entries: a model step whose structured output has an array of objects with
/// a `title` and a `status` (what the report guide asks for), as `(step id, field)`.
fn narrative_of(nodes: &[Json]) -> Option<(String, String)> {
    nodes.iter().filter(|node| type_of(node) == "llm").find_map(|step| {
        let properties = step.pointer("/structured_output/schema/properties")?.as_object()?;
        properties.iter().find_map(|(field, schema)| {
            let item = schema.pointer("/items/properties")?;
            (item.get("title").is_some() && item.get("status").is_some())
                .then(|| (id_of(step).to_owned(), field.clone()))
        })
    })
}

/// The phrases the narrative step forbids by `revise.checks.forbid` (a rubric the person already wrote).
fn forbidden_texts(nodes: &[Json], narrative: &str) -> Vec<String> {
    nodes
        .iter()
        .find(|node| id_of(node) == narrative)
        .and_then(|step| step.pointer("/revise/checks/forbid")?.as_array())
        .into_iter()
        .flatten()
        .filter_map(|rule| rule.get("text")?.as_str().map(str::to_owned))
        .collect()
}

/// Puts `chain` (steps in order) in front of the `end` step: every edge into `end` goes to the chain's first step.
fn insert_before_end(document: &mut serde_json::Map<String, Json>, chain: Vec<Json>) -> bool {
    let Some(graph) = document.get_mut("graph").and_then(Json::as_object_mut) else { return false };
    let end = graph
        .get("nodes")
        .and_then(Json::as_array)
        .and_then(|nodes| nodes.iter().find(|node| type_of(node) == "end").map(|node| id_of(node).to_owned()));
    let Some(end) = end else { return false };
    let ids: Vec<String> = chain.iter().map(|node| id_of(node).to_owned()).collect();
    let Some(first) = ids.first().cloned() else { return false };
    let Some(edges) = graph.get_mut("edges").and_then(Json::as_array_mut) else { return false };
    for edge in edges.iter_mut() {
        if edge.get("target").and_then(Json::as_str) == Some(end.as_str()) {
            edge["target"] = json!(first);
        }
    }
    let mut path = ids.clone();
    path.push(end);
    let mut from = path[0].clone();
    for next in &path[1..] {
        edges.push(json!({ "source": from, "target": next }));
        from = next.clone();
    }
    if let Some(nodes) = graph.get_mut("nodes").and_then(Json::as_array_mut) {
        // New steps go before `end`, which stays last.
        let at = nodes.iter().position(|node| type_of(node) == "end").unwrap_or(nodes.len());
        for (offset, node) in chain.into_iter().enumerate() {
            nodes.insert(at + offset, node);
        }
    }
    true
}

fn add_output(document: &mut serde_json::Map<String, Json>, variable: &str, step: &str, field: &str) {
    let Some(end) = document
        .get_mut("graph")
        .and_then(|graph| graph.get_mut("nodes"))
        .and_then(Json::as_array_mut)
        .and_then(|nodes| nodes.iter_mut().find(|node| type_of(node) == "end"))
    else {
        return;
    };
    let output = json!({ "variable": variable, "value_selector": [step, "data", field] });
    match end.get_mut("outputs").and_then(Json::as_array_mut) {
        Some(outputs) => outputs.push(output),
        None => end["outputs"] = json!([output]),
    }
}

fn qc_chain(nodes: &[Json], month: Option<&str>, narrative: Option<&str>) -> Vec<Json> {
    let mut sections = vec![json!({ "heading": "Checks run", "items": rule_lines(nodes) })];
    for check in nodes.iter().filter(|node| type_of(node) == "rule-check") {
        sections.push(json!({ "heading": format!("Flags of {}", id_of(check).replace('_', " ")), "items": format!("{{{{#{}.flags#}}}}", id_of(check)) }));
    }
    if let Some(narrative) = narrative {
        sections.push(json!({ "heading": "Numbers in the text that the facts do not hold", "items": format!("{{{{#{narrative}.unsupported#}}}}") }));
    }
    let report_title = match month {
        Some(name) => format!("QC report {{{{#start.{name}#}}}}"),
        None => "QC report".to_owned(),
    };
    vec![
        json!({ "id": QC_STEP, "type": RENDER, "title": "Write the QC report", "report_title": report_title, "sections": sections }),
        json!({
            "id": SAVE_QC_STEP, "type": WRITE, "title": "Save the QC report",
            "path": file_of("qc", month), "content": format!("{{{{#{QC_STEP}.data.markdown#}}}}"),
            "overwrite": true, "create_parents": true,
        }),
    ]
}

fn evaluation_chain(nodes: &[Json], month: Option<&str>, narrative: &str, field: &str) -> Vec<Json> {
    let mut compare = json!({
        "id": EVALUATE_STEP, "type": COMPARE, "title": "Compare the narrative with the reference",
        "actual": format!("{{{{#{narrative}.structured_output.{field}#}}}}"),
        "reference": "{{#read_reference.data.content#}}",
        "report_title": match month { Some(name) => format!("Narrative evaluation {{{{#start.{name}#}}}}"), None => "Narrative evaluation".to_owned() },
    });
    let forbid = forbidden_texts(nodes, narrative);
    if !forbid.is_empty() {
        compare["rubric"] = json!({ "forbid": forbid });
    }
    vec![
        json!({ "id": "read_reference", "type": READ, "title": "Read the reference narrative", "path": format!("uploads/{{{{#start.{REFERENCE_INPUT}#}}}}") }),
        json!({
            "id": "reference_check", "type": "text-check", "title": "Make sure the reference holds no email or phone number",
            "text": ["read_reference", "data", "content"], "forbid": [{ "detect": "email" }, { "detect": "phone" }], "on_fail": "error",
        }),
        compare,
        json!({
            "id": SAVE_EVALUATION_STEP, "type": WRITE, "title": "Save the evaluation",
            "path": file_of("evaluation", month), "content": format!("{{{{#{EVALUATE_STEP}.data.markdown#}}}}"),
            "overwrite": true, "create_parents": true,
        }),
    ]
}

/// `flow_yaml` with the QC report and the evaluation steps the builder says were asked for; unchanged when none
/// neither, when the catalog lacks the plugins, or when they are there already.
pub(super) fn add_evaluation_steps(flow_yaml: String, extras: ExtraFiles) -> String {
    let (wants_qc, wants_evaluation) = (extras.qc_report, extras.evaluation);
    if (!wants_qc && !wants_evaluation) || !catalog_has(RENDER) || !catalog_has(COMPARE) || !catalog_has(WRITE) {
        return flow_yaml;
    }
    let Ok(Json::Object(mut document)) = serde_saphyr::from_str::<Json>(&flow_yaml) else { return flow_yaml };
    let Some(nodes) = document.get("graph").and_then(|graph| graph.get("nodes")).and_then(Json::as_array).cloned()
    else {
        return flow_yaml;
    };
    let month = month_input(&nodes);
    let narrative = narrative_of(&nodes);
    let has = |id: &str| nodes.iter().any(|node| id_of(node) == id);
    let mut changed = false;

    if wants_evaluation && !has(EVALUATE_STEP) && catalog_has(READ) {
        if let Some((step, field)) = &narrative {
            let chain = evaluation_chain(&nodes, month.as_deref(), step, field);
            if insert_before_end(&mut document, chain) {
                add_start_input(&mut document);
                add_output(&mut document, "evaluation_file", SAVE_EVALUATION_STEP, "path");
                changed = true;
            }
        }
    }
    if wants_qc && !has(QC_STEP) && nodes.iter().any(|node| type_of(node) == "rule-check") {
        let chain = qc_chain(&nodes, month.as_deref(), narrative.as_ref().map(|(step, _)| step.as_str()));
        if insert_before_end(&mut document, chain) {
            add_output(&mut document, "qc_report_file", SAVE_QC_STEP, "path");
            changed = true;
        }
    }
    if !changed {
        return flow_yaml;
    }
    serde_saphyr::to_string(&Json::Object(document)).unwrap_or(flow_yaml)
}

fn add_start_input(document: &mut serde_json::Map<String, Json>) {
    let Some(start) = document
        .get_mut("graph")
        .and_then(|graph| graph.get_mut("nodes"))
        .and_then(Json::as_array_mut)
        .and_then(|nodes| nodes.iter_mut().find(|node| type_of(node) == "start"))
    else {
        return;
    };
    let variable = json!({ "variable": REFERENCE_INPUT, "type": "file", "required": true, "label": "Reference narrative (Markdown, a `## heading` per entry)" });
    match start.get_mut("variables").and_then(Json::as_array_mut) {
        Some(variables)
            if !variables.iter().any(|v| v.get("variable").and_then(Json::as_str) == Some(REFERENCE_INPUT)) =>
        {
            variables.push(variable);
        }
        Some(_) => {}
        None => start["variables"] = json!([variable]),
    }
}

/// `flow_yaml` without the model's own copy of the QC report: a step that writes the file the app's `save_qc_report`
/// writes (the same path), and the model step that wrote its text when nothing else reads it. The guide tells the
/// model the app adds the report; a model that wrote it anyway made two reports of one file (round 18's p1: a model
/// summary and the `text-compare` report both written to `reports/qc-<month>.md`).
pub(super) fn drop_model_copy_of_qc_report(flow_yaml: String) -> String {
    let Ok(Json::Object(mut document)) = serde_saphyr::from_str::<Json>(&flow_yaml) else { return flow_yaml };
    let Some(graph) = document.get_mut("graph").and_then(Json::as_object_mut) else { return flow_yaml };
    let Some(nodes) = graph.get("nodes").and_then(Json::as_array).cloned() else { return flow_yaml };
    let Some(app_path) = nodes
        .iter()
        .find(|node| id_of(node) == SAVE_QC_STEP)
        .and_then(|node| node.get("path")?.as_str().map(str::to_owned))
    else {
        return flow_yaml;
    };
    let mut gone: Vec<String> = Vec::new();
    for copy in nodes.iter().filter(|node| {
        type_of(node) == WRITE
            && id_of(node) != SAVE_QC_STEP
            && node.get("path").and_then(Json::as_str) == Some(app_path.as_str())
    }) {
        gone.push(id_of(copy).to_owned());
        // The model step whose text it saved goes too when nothing else reads it.
        let content = copy.get("content").and_then(Json::as_str).unwrap_or_default();
        let author = nodes.iter().find(|node| {
            type_of(node) == "llm"
                && (content.contains(&format!("#{}.", id_of(node))) || content.contains(&format!("[{},", id_of(node))))
        });
        if let Some(author) = author {
            let id = id_of(author);
            let read_elsewhere = nodes.iter().any(|other| {
                id_of(other) != id
                    && !gone.contains(&id_of(other).to_owned())
                    && id_of(other) != id_of(copy)
                    && (other.to_string().contains(&format!("#{id}."))
                        || other.to_string().contains(&format!("\"{id}\",")))
            });
            if !read_elsewhere {
                gone.push(id.to_owned());
            }
        }
    }
    if gone.is_empty() {
        return flow_yaml;
    }
    if let Some(list) = graph.get_mut("nodes").and_then(Json::as_array_mut) {
        list.retain(|node| !gone.contains(&id_of(node).to_owned()));
    }
    for id in &gone {
        super::broken_check::join_around(graph, id);
    }
    log::info!("the model's own QC report step(s) {gone:?} are left out: the app writes that file");
    serde_saphyr::to_string(&Json::Object(document)).unwrap_or(flow_yaml)
}

/// The sentences of the reply about the files the run saves, from the document; `None` when it has neither step.
pub(super) fn files_line(flow_yaml: &str, language: Language) -> Option<String> {
    let document: Json = serde_saphyr::from_str(flow_yaml).ok()?;
    let nodes = document.pointer("/graph/nodes")?.as_array()?;
    let path_of = |id: &str| {
        nodes.iter().find(|node| id_of(node) == id).and_then(|node| node.get("path")?.as_str().map(str::to_owned))
    };
    let wording = wording(language);
    let mut lines: Vec<String> = Vec::new();
    let (qc_line, eval_line) = (wording.first()?, wording.get(1)?);
    if let Some(path) = path_of(SAVE_QC_STEP) {
        lines.push(qc_line.replace("{qc}", &format!("`{path}`")));
    }
    if let Some(path) = path_of(SAVE_EVALUATION_STEP) {
        lines.push(eval_line.replace("{eval}", &format!("`{path}`")));
    }
    (!lines.is_empty()).then(|| lines.join(" "))
}

fn wording(language: Language) -> Vec<String> {
    let wanted = if language == Language::Indonesian { "## id" } else { "## en" };
    let mut found = false;
    let mut lines: Vec<String> = Vec::new();
    for line in TEXT.lines() {
        if line.starts_with("## ") {
            found = line.trim() == wanted;
        } else if found && !line.trim().is_empty() {
            lines.push(line.trim().to_owned());
        }
    }
    lines
}

#[cfg(test)]
mod tests;
