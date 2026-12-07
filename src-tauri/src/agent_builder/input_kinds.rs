//! A `file` input is read by a step that takes another kind of file.
//!
//! The thirteenth measure of the report builder labelled the input of the template workbook "Template
//! report deck (PowerPoint)" and read its sheets with `excel-csv.read`: the person (or the test) picked the
//! deck for that input, and the run stopped after one second with "`input` must be a .csv, .tsv, .txt,
//! .xlsx file". Nothing checked that the kind a label names is the kind the step reads. Here the label of
//! each `file` input says its kind (PowerPoint, Excel, CSV, Parquet), and so does the attached file the
//! input stands for; a step that reads the input as another kind sends the draft back.
//!
//! Given up like the other checks ([`super::waivers`]) when the label is only loose wording.

use serde_json::Value as Json;

use super::example_inputs::start_input_of;
use super::file_structure::ExampleFileInfo;
use super::input_files::file_of_input;

/// What a file is, from its label or its extension.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Kind {
    Deck,
    Workbook,
    Csv,
    Parquet,
}

impl Kind {
    fn name(self) -> &'static str {
        match self {
            Kind::Deck => "PowerPoint deck",
            Kind::Workbook => "Excel workbook",
            Kind::Csv => "CSV file",
            Kind::Parquet => "Parquet file",
        }
    }
}

/// The kinds a label names; a label that names two ("Excel summary as CSV") says nothing sure.
fn kinds_in(text: &str) -> Vec<Kind> {
    let lowered = text.to_lowercase();
    let words: Vec<&str> = lowered.split(|character: char| !character.is_alphanumeric()).collect();
    let has = |list: &[&str]| words.iter().any(|word| list.contains(word));
    let mut found = Vec::new();
    if has(&["powerpoint", "pptx", "deck", "slides"]) {
        found.push(Kind::Deck);
    }
    if has(&["excel", "xlsx", "workbook", "spreadsheet"]) {
        found.push(Kind::Workbook);
    }
    if has(&["csv", "tsv"]) {
        found.push(Kind::Csv);
    }
    if has(&["parquet"]) {
        found.push(Kind::Parquet);
    }
    found
}

fn kind_of_file(file: &ExampleFileInfo) -> Option<Kind> {
    match file.name.rsplit_once('.').map(|(_, extension)| extension.to_lowercase()).as_deref() {
        Some("csv" | "tsv") => Some(Kind::Csv),
        Some("parquet") => Some(Kind::Parquet),
        Some("xlsx" | "xlsm" | "xls") => Some(Kind::Workbook),
        Some("pptx") => Some(Kind::Deck),
        _ => None,
    }
}

/// The kinds a step reads its input as: `excel-csv` steps read a workbook or a CSV, `pptx-template` a deck.
fn kinds_read_by(step_type: &str) -> Option<&'static [Kind]> {
    match step_type.split('.').next()? {
        "excel-csv" => Some(&[Kind::Workbook, Kind::Csv]),
        "pptx-template" => Some(&[Kind::Deck]),
        _ => None,
    }
}

/// The `{{#start.<input>#}}` inputs a step reads as a file: `input` of an `excel-csv` step, `template`
/// (and `map`) of a `pptx-template` step.
fn inputs_read(node: &Json) -> Vec<String> {
    ["input", "template"]
        .iter()
        .filter_map(|key| node.get(*key).and_then(Json::as_str))
        .filter_map(start_input_of)
        .map(str::to_owned)
        .collect()
}

/// The problem to send back when a `file` input is read by a step of another kind than the input is:
/// by its label (or the attached file it stands for), or `None`.
pub(super) fn input_kind_problem(flow_yaml: &str, files: &[ExampleFileInfo]) -> Option<String> {
    let document: Json = serde_saphyr::from_str(flow_yaml).ok()?;
    let nodes = document.pointer("/graph/nodes")?.as_array()?;
    let mut problems: Vec<String> = Vec::new();
    for node in nodes {
        let step = node.get("id").and_then(Json::as_str).unwrap_or("?");
        let step_type = node.get("type").and_then(Json::as_str).unwrap_or_default();
        let Some(reads) = kinds_read_by(step_type) else { continue };
        for input in inputs_read(node) {
            let label = nodes
                .iter()
                .filter(|start| start.get("type").and_then(Json::as_str) == Some("start"))
                .filter_map(|start| start.get("variables").and_then(Json::as_array))
                .flatten()
                .find(|variable| variable.get("variable").and_then(Json::as_str) == Some(input.as_str()))
                .and_then(|variable| variable.get("label").and_then(Json::as_str))
                .unwrap_or_default();
            let named = kinds_in(label);
            // The file the input stands for decides when it is known; the label when it is not.
            let kind = match file_of_input(nodes, &input, files).and_then(kind_of_file) {
                Some(kind) => Some(kind),
                None if named.len() == 1 => Some(named[0]),
                None => None,
            };
            let Some(kind) = kind else { continue };
            if reads.contains(&kind) {
                continue;
            }
            let wanted = reads.iter().map(|kind| kind.name()).collect::<Vec<_>>().join(" or ");
            let attached: Vec<String> = files
                .iter()
                .filter(|file| kind_of_file(file).is_some_and(|found| reads.contains(&found)))
                .map(|file| format!("`{}`", file.name))
                .collect();
            let hint = if attached.is_empty() {
                String::new()
            } else {
                format!(" The attached files of that kind are {}.", attached.join(", "))
            };
            let entry = format!(
                "step `{step}` (`{step_type}`) reads the input `{input}` labelled \"{label}\", which is a {}, but it takes a {wanted}.{hint}",
                kind.name()
            );
            if !problems.contains(&entry) {
                problems.push(entry);
            }
        }
    }
    (!problems.is_empty()).then(|| {
        format!(
            "{}. A step reads a file of another kind than the input is: the run stops at once, because the file the \
             person picks for the input is the kind its label says. Read the sheets through the input of the workbook \
             (one `file` input per attached file, each labelled after its file and its kind), or give the input the \
             label of the file the step really reads",
            problems.join("; ")
        )
    })
}

#[cfg(test)]
mod tests;
