//! A step inside a loop reads a field its rows do not have.
//!
//! Item 378's rerun 4, uc04: the agent went over the rows of the sample inbox file (`id, received_at, from, subject, body`)
//! and read each email by `{{#triage_each.item.uid#}}`. The file has no `uid`: the first run stopped at "`uid` is
//! required" on the first row. The loop's rows are the rows of a sheet the app has read, so the fields a step may read of
//! `<loop>.item` are the columns of that sheet, the same as a SQL step may only read the columns of its tables.
//!
//! Only the loops over the rows of an `excel-csv.read` of an attached example file are checked: any other source of rows
//! (a query, a plugin's list) has fields the app cannot know.

use serde_json::Value as Json;

use super::file_structure::ExampleFileInfo;
use super::sql_checks::read_paths;

/// The columns of the rows the `excel-csv.read` step `read` gives, when the attached file it reads is known.
fn columns_of_read(read: &Json, nodes: &[Json], files: &[ExampleFileInfo]) -> Option<(String, Vec<String>)> {
    if read.get("type").and_then(Json::as_str) != Some("excel-csv.read")
        || read.get("range").is_some()
        || read.get("header_row").and_then(Json::as_u64) == Some(0)
    {
        return None;
    }
    let input = super::example_inputs::start_input_of(read.get("input")?.as_str()?)?;
    let file = super::input_files::file_of_input(nodes, input, files)?;
    let columns: Vec<String> = match read.get("sheet").and_then(Json::as_str).map(str::trim) {
        Some(sheet) => file
            .sheet_columns
            .iter()
            .filter(|candidate| candidate.sheet == sheet)
            .flat_map(|candidate| candidate.columns.iter().cloned())
            .collect(),
        None if file.sheet_columns.len() > 1 => return None,
        None => file.columns.clone(),
    };
    (!columns.is_empty()).then(|| (format!("`{}`", file.name), columns))
}

/// The problem to send back when a step reads `<loop>.item.<field>` and the rows of the loop have no such column;
/// `None` otherwise (also without example files).
pub(super) fn item_field_problem(flow_yaml: &str, files: &[ExampleFileInfo]) -> Option<String> {
    if files.is_empty() {
        return None;
    }
    let document: Json = serde_saphyr::from_str(flow_yaml).ok()?;
    let nodes = document.pointer("/graph/nodes")?.as_array()?;
    let mut problems: Vec<String> = Vec::new();
    for each in nodes.iter().filter(|node| node.get("type").and_then(Json::as_str) == Some("iteration")) {
        let Some(id) = each.get("id").and_then(Json::as_str) else { continue };
        let Some(selector) = each.get("iterator_selector").and_then(Json::as_array) else { continue };
        let names: Vec<&str> = selector.iter().filter_map(Json::as_str).collect();
        let [read_id, "data", "rows"] = names.as_slice() else { continue };
        let Some(read) = nodes.iter().find(|node| node.get("id").and_then(Json::as_str) == Some(*read_id)) else {
            continue;
        };
        let Some((from, columns)) = columns_of_read(read, nodes, files) else { continue };
        let mut reported: Vec<String> = Vec::new();
        for reader in nodes.iter().filter(|node| node.get("id").and_then(Json::as_str) != Some(id)) {
            for path in read_paths(reader, id) {
                let parts: Vec<&str> = path.iter().map(String::as_str).collect();
                let [_, "item", field, ..] = parts.as_slice() else { continue };
                let field = field.trim();
                if field.is_empty()
                    || columns.iter().any(|column| column.trim().eq_ignore_ascii_case(field))
                    || reported.iter().any(|seen| seen == field)
                {
                    continue;
                }
                reported.push(field.to_owned());
                let step = reader.get("id").and_then(Json::as_str).unwrap_or("?");
                let list: Vec<String> = columns.iter().take(40).map(|column| format!("\"{column}\"")).collect();
                problems.push(format!(
                    "step `{step}` reads `{id}.item.{field}`, but the rows `{id}` goes over (the rows of {from}) have no \
                     column \"{field}\": their columns are {}. Read one of those, or take the value from a step that \
                     gives it (a plugin step that lists the messages gives their ids), never from a column the file \
                     does not have",
                    list.join(", ")
                ));
            }
        }
    }
    (!problems.is_empty()).then(|| problems.join("; "))
}
