//! Which attached example file a `file` start input stands for.
//!
//! A start input is named by the model, not by the person, but it is named after its file
//! (`template_detail_report` or the label "template-detail-report.xlsx" for `template-detail-report.xlsx`),
//! so the file an input stands for can be told when exactly one attached file matches. That tells
//! the draft checks which columns a `duckdb.query` file table has, and lets the app mend a sheet
//! read through the input of a workbook that does not have it (`No sheet "summary"; sheets: ...`
//! stopped runs that otherwise read the right sheet).

use serde_json::{json, Value as Json};

use super::example_inputs::start_input_of;
use super::file_structure::ExampleFileInfo;

/// Letters and digits of `text`, lowercase: `template-detail-report.xlsx` and `template_detail_report`
/// both give `templatedetailreport`.
fn squash(text: &str) -> String {
    text.chars().filter(|character| character.is_alphanumeric()).flat_map(char::to_lowercase).collect()
}

/// The file name without its extension.
fn stem(name: &str) -> &str {
    name.rsplit_once('.').map_or(name, |(stem, _)| stem)
}

/// The `file` start inputs of the draft with their names and labels (squashed).
fn file_inputs(nodes: &[Json]) -> Vec<(String, Vec<String>)> {
    nodes
        .iter()
        .filter(|node| node.get("type").and_then(Json::as_str) == Some("start"))
        .filter_map(|node| node.get("variables").and_then(Json::as_array))
        .flatten()
        .filter(|variable| variable.get("type").and_then(Json::as_str) == Some("file"))
        .filter_map(|variable| {
            let name = variable.get("variable")?.as_str()?.to_owned();
            let mut names = vec![squash(&name)];
            if let Some(label) = variable.get("label").and_then(Json::as_str) {
                names.push(squash(label));
            }
            Some((name, names))
        })
        .collect()
}

/// Whether an input called `names` stands for `file`: one of its names is the file's name (without
/// extension) or holds it.
fn stands_for(names: &[String], file: &ExampleFileInfo) -> bool {
    let wanted = squash(stem(&file.name));
    wanted.len() >= 3 && names.iter().any(|name| name == &wanted || name.contains(&wanted))
}

/// The attached file the start input `input` stands for; `None` when none or several match.
pub(super) fn file_of_input<'a>(
    nodes: &[Json],
    input: &str,
    files: &'a [ExampleFileInfo],
) -> Option<&'a ExampleFileInfo> {
    let inputs = file_inputs(nodes);
    let (_, names) = inputs.iter().find(|(name, _)| name == input)?;
    let mut matching = files.iter().filter(|file| stands_for(names, file));
    let first = matching.next()?;
    matching.next().is_none().then_some(first)
}

/// The start input that stands for `file`; `None` when none or several match.
fn input_of_file(nodes: &[Json], file: &ExampleFileInfo) -> Option<String> {
    let mut matching = file_inputs(nodes).into_iter().filter(|(_, names)| stands_for(names, file));
    let first = matching.next()?;
    matching.next().is_none().then_some(first.0)
}

/// `flow_yaml` with the `input` of each `excel-csv.read`, `excel-csv.extract_blocks` and
/// `excel-csv.list_sheets`-free step that names a sheet only one attached workbook has set to the
/// input of that workbook, when the step reads it through the input of another attached file.
/// Returned as it is when nothing is certain: a sheet two workbooks have, an input no file matches.
pub(super) fn mend_sheet_inputs(flow_yaml: String, files: &[ExampleFileInfo]) -> String {
    if files.iter().filter(|file| !file.sheets.is_empty()).count() < 2 {
        return flow_yaml;
    }
    let Ok(Json::Object(mut document)) = serde_saphyr::from_str::<Json>(&flow_yaml) else { return flow_yaml };
    let Some(nodes) = document.get("graph").and_then(|graph| graph.get("nodes")).and_then(Json::as_array).cloned()
    else {
        return flow_yaml;
    };
    let Some(nodes_mut) =
        document.get_mut("graph").and_then(|graph| graph.get_mut("nodes")).and_then(Json::as_array_mut)
    else {
        return flow_yaml;
    };
    let mut mended = 0;
    for node in nodes_mut.iter_mut().filter(|node| {
        matches!(node.get("type").and_then(Json::as_str), Some("excel-csv.read" | "excel-csv.extract_blocks"))
    }) {
        let Some(sheet) = node.get("sheet").and_then(Json::as_str).map(|sheet| sheet.trim().to_owned()) else {
            continue;
        };
        let Some(input) = node.get("input").and_then(Json::as_str).and_then(start_input_of).map(str::to_owned) else {
            continue;
        };
        let mut owners = files.iter().filter(|file| file.sheets.iter().any(|name| *name == sheet));
        let (Some(owner), None) = (owners.next(), owners.next()) else { continue };
        // Only when the input is known to stand for another file, so an input no file matches is left alone.
        let Some(current) = file_of_input(&nodes, &input, files) else { continue };
        if current.name == owner.name {
            continue;
        }
        let Some(right) = input_of_file(&nodes, owner) else { continue };
        node["input"] = json!(format!("uploads/{{{{#start.{right}#}}}}"));
        mended += 1;
    }
    if mended == 0 {
        return flow_yaml;
    }
    match serde_saphyr::to_string(&Json::Object(document)) {
        Ok(yaml) => {
            log::info!("{mended} sheet step(s) now read through the input of the workbook that has the sheet");
            yaml
        }
        Err(error) => {
            log::warn!("could not write the document back after mending sheet inputs: {error}");
            flow_yaml
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn book(name: &str, sheets: &[&str]) -> ExampleFileInfo {
        ExampleFileInfo {
            name: name.into(),
            sheets: sheets.iter().map(|sheet| (*sheet).to_owned()).collect(),
            ..ExampleFileInfo::default()
        }
    }

    fn files() -> Vec<ExampleFileInfo> {
        vec![
            book("template-detail-report.xlsx", &["summary", "Uplift"]),
            book("monthly-segment-campaign.xlsx", &["Segments", "Uplift"]),
            ExampleFileInfo { name: "raw-transactions.csv".into(), ..ExampleFileInfo::default() },
        ]
    }

    fn flow(input: &str, sheet: &str) -> String {
        format!(
            "graph:\n  nodes:\n    - id: start\n      type: start\n      variables:\n        - {{ variable: template_detail_report, type: file, label: \"Detail report\" }}\n        - {{ variable: seg, type: file, label: \"monthly-segment-campaign.xlsx\" }}\n    - {{ id: read, type: excel-csv.read, input: \"uploads/{{{{#start.{input}#}}}}\", sheet: {sheet} }}\n"
        )
    }

    #[test]
    fn inputs_are_matched_to_files_by_their_names_and_labels() {
        let flow = flow("seg", "summary");
        let document: Json = serde_saphyr::from_str(&flow).unwrap();
        let nodes = document.pointer("/graph/nodes").unwrap().as_array().unwrap();
        let files = files();
        assert_eq!(
            file_of_input(nodes, "template_detail_report", &files).map(|file| file.name.as_str()),
            Some("template-detail-report.xlsx")
        );
        assert_eq!(
            file_of_input(nodes, "seg", &files).map(|file| file.name.as_str()),
            Some("monthly-segment-campaign.xlsx")
        );
        assert!(file_of_input(nodes, "missing", &files).is_none());
    }

    #[test]
    fn a_sheet_read_through_another_workbooks_input_is_mended_when_it_is_certain() {
        let wrong = flow("seg", "summary");
        let mended = mend_sheet_inputs(wrong.clone(), &files());
        assert!(mended.contains("uploads/{{#start.template_detail_report#}}"), "{mended}");
        // Already right, a sheet both workbooks have, an unknown sheet: untouched.
        for same in [flow("template_detail_report", "summary"), flow("seg", "Uplift"), flow("seg", "Nowhere")] {
            assert_eq!(mend_sheet_inputs(same.clone(), &files()), same);
        }
    }
}
