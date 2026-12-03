//! What a repair request learns when a `duckdb.query` step failed in a run ("Ask the builder to
//! fix this step").
//!
//! DuckDB's own message names one column and a "candidate binding" or none, and a model that only
//! has it often rewrote the same SQL (`No changes were needed`) or swapped one wrong column for
//! another. The attached files' columns are known, so the request gets them: what each table of the
//! failed step holds, how an earlier query can be read, and what the kind of error usually means.

use serde_json::Value as Json;

use super::file_structure::ExampleFileInfo;

/// Most columns listed for one table.
const MAX_COLUMNS: usize = 40;
/// Most steps described.
const MAX_STEPS: usize = 3;

fn quoted(columns: &[String]) -> String {
    columns.iter().take(MAX_COLUMNS).map(|column| format!("\"{}\"", column.trim())).collect::<Vec<_>>().join(", ")
}

/// The text between the first `"` pair after `marker` in `text`: `Referenced column "x"` gives `x`.
fn quoted_after<'a>(text: &'a str, marker: &str) -> Option<&'a str> {
    let rest = &text[text.find(marker)? + marker.len()..];
    let rest = &rest[rest.find('"')? + 1..];
    Some(&rest[..rest.find('"')?])
}

/// The query a DuckDB error names (``query `facts`: ...``).
fn failed_query(instruction: &str) -> Option<&str> {
    let rest = &instruction[instruction.find("query `")? + "query `".len()..];
    Some(&rest[..rest.find('`')?])
}

/// What the error kind usually means in this app's `duckdb.query` step.
fn hint_for(error: &str) -> Option<&'static str> {
    let lower = error.to_lowercase();
    if lower.contains("ambiguous reference") {
        Some("Two tables of the query have a column with that name: write it with the table's alias in every query that joins them (`t.storefront`).")
    } else if lower.contains("aggregate function calls cannot be nested") {
        Some("An aggregate (`sum`, `list`, `count`) cannot sit inside another: compute the inner one in an earlier entry of `queries` and aggregate its result.")
    } else if lower.contains("syntax error") {
        Some("A struct is `{'key': value, ...}` with a colon after each key, a list is `[a, b]`, and `json_object('key', value)` takes pairs; check commas, parentheses and that no query ends with a comma.")
    } else if lower.contains("aliases cannot be used") {
        Some("A column alias made in a SELECT cannot be used inside an aggregate of the same SELECT: aggregate the original column, or select the alias in an earlier query and aggregate that.")
    } else if lower.contains("unnamed struct") {
        Some("Select the facts as one named column holding a struct with keys: `SELECT {'a': x, 'b': y} AS facts FROM ...`; a struct without keys (`row(...)`, `(a, b)`) cannot become a table.")
    } else if lower.contains("subquery returns") {
        Some("A subquery used as a value must return one column: put its columns in one struct `{'a': x, 'b': y}` or return `list(...)`.")
    } else if lower.contains("cannot be referenced before it is defined") {
        Some("An alias made in a SELECT cannot be used in the same SELECT: repeat the expression, or select it in an earlier query and read that.")
    } else if lower.contains("does not exist") && lower.contains("table") {
        Some("A query reads a table by the name it has in `tables` or the `name` of an earlier query, and a query cannot read a query written after it.")
    } else if lower.contains("not found in from clause") || lower.contains("referenced column") {
        Some("A query can use only the columns of the tables and earlier queries in its own FROM or JOIN; an earlier query has only the columns it SELECTs (under their aliases). Select the column in that query, or read it from the table that has it.")
    } else {
        None
    }
}

/// The note to add to a repair request whose `instruction` carries a DuckDB error of a step of
/// `flow_yaml`, with the columns of the attached files and what the error usually means; `None`
/// for any other request.
pub(super) fn repair_note(instruction: &str, flow_yaml: &str, files: &[ExampleFileInfo]) -> Option<String> {
    let is_duckdb_error = ["Binder Error", "Catalog Error", "Parser Error", "Conversion Error", "Invalid Input Error"]
        .iter()
        .any(|kind| instruction.contains(kind));
    if !is_duckdb_error {
        return None;
    }
    let document: Json = serde_saphyr::from_str(flow_yaml).ok()?;
    let nodes = document.pointer("/graph/nodes")?.as_array()?;
    let duckdb: Vec<&Json> =
        nodes.iter().filter(|node| node.get("type").and_then(Json::as_str) == Some("duckdb.query")).collect();
    // The step the person names (by title or id), else every SQL step.
    let named: Vec<&Json> = duckdb
        .iter()
        .copied()
        .filter(|node| {
            ["title", "id"].iter().any(|key| {
                node.get(key).and_then(Json::as_str).is_some_and(|text| !text.is_empty() && instruction.contains(text))
            })
        })
        .collect();
    let steps = if named.is_empty() { duckdb } else { named };
    if steps.is_empty() {
        return None;
    }
    let mut lines = vec![
        "The SQL error above comes from DuckDB. The columns that exist (from the attached files, written exactly \
         as they are):"
            .to_owned(),
    ];
    for step in steps.iter().take(MAX_STEPS) {
        let id = step.get("id").and_then(Json::as_str).unwrap_or("?");
        lines.push(format!("- step `{id}`:"));
        let Some(tables) = step.get("tables").and_then(Json::as_object) else { continue };
        for (name, spec) in tables {
            if let Some(path) = spec.get("path").and_then(Json::as_str) {
                let own: Vec<String> = files
                    .iter()
                    .filter(|file| file.sheets.is_empty() && !file.columns.is_empty())
                    .map(|file| format!("`{}`: {}", file.name, quoted(&file.columns)))
                    .collect();
                if own.is_empty() {
                    lines.push(format!("  - `{name}`: the file `{path}`"));
                } else {
                    lines.push(format!(
                        "  - `{name}`: the file `{path}`; the attached CSV and Parquet files have the columns {}",
                        own.join("; ")
                    ));
                }
            } else if let Some(rows) = spec.get("rows").and_then(Json::as_str) {
                let sheet = read_sheet(rows, nodes);
                let columns = sheet.as_deref().and_then(|sheet| {
                    files.iter().flat_map(|file| &file.sheet_columns).find(|candidate| candidate.sheet == sheet)
                });
                match (sheet, columns) {
                    (Some(sheet), Some(columns)) => lines.push(format!(
                        "  - `{name}`: the rows of sheet \"{sheet}\", columns {}",
                        quoted(&columns.columns)
                    )),
                    _ => lines.push(format!("  - `{name}`: rows read from an earlier step")),
                }
            }
        }
        if let Some(queries) = step.get("queries").and_then(Json::as_array) {
            let names: Vec<&str> = queries.iter().filter_map(|query| query.get("name")?.as_str()).collect();
            if !names.is_empty() {
                lines.push(format!(
                    "  - earlier queries, each readable as a table with only the columns it SELECTs: {}",
                    names.iter().map(|name| format!("`{name}`")).collect::<Vec<_>>().join(", ")
                ));
            }
        }
    }
    if let Some(query) = failed_query(instruction) {
        lines.push(format!("The failing query is `{query}`: check each column it uses against the tables it reads."));
    }
    if let Some(column) = ["Referenced column", "column name", "Column", "Values list"]
        .iter()
        .find_map(|marker| quoted_after(instruction, marker))
    {
        lines.push(format!(
            "The column \"{column}\" of the error is not a column of the table the query reads it from."
        ));
    }
    if let Some(hint) = hint_for(instruction) {
        lines.push(hint.to_owned());
    }
    lines.push(
        "Change the SQL so it differs from the failing one and uses only columns listed here; the document must not \
         come back unchanged."
            .to_owned(),
    );
    Some(lines.join("\n"))
}

/// The sheet a `rows` template (`{{#read.data.rows#}}`) reads, from the `excel-csv.read` step it names.
fn read_sheet(rows: &str, nodes: &[Json]) -> Option<String> {
    let step = rows.trim().strip_prefix("{{#")?.split('.').next()?;
    let read = nodes.iter().find(|node| node.get("id").and_then(Json::as_str) == Some(step))?;
    Some(read.get("sheet")?.as_str()?.trim().to_owned())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::agent_builder::file_structure::SheetColumns;

    const FLOW: &str = "graph:\n  nodes:\n    - id: read_u\n      type: excel-csv.read\n      sheet: Uplift Summary\n    - id: numbers\n      type: duckdb.query\n      title: Compute the numbers\n      tables:\n        sales: { path: \"uploads/{{#start.sales#}}\" }\n        uplift: { rows: \"{{#read_u.data.rows#}}\" }\n      queries:\n        - { name: per_brand, sql: SELECT 1 }\n      sql: SELECT 2\n";

    fn files() -> Vec<ExampleFileInfo> {
        vec![
            ExampleFileInfo {
                name: "raw.csv".into(),
                columns: vec!["storefront".into(), "gmv".into()],
                ..ExampleFileInfo::default()
            },
            ExampleFileInfo {
                name: "seg.xlsx".into(),
                sheets: vec!["Uplift Summary".into()],
                sheet_columns: vec![SheetColumns {
                    sheet: "Uplift Summary".into(),
                    columns: vec!["Campaign".into(), "Total GMV".into()],
                }],
                ..ExampleFileInfo::default()
            },
        ]
    }

    #[test]
    fn a_binder_error_gets_the_columns_that_exist_and_what_it_usually_means() {
        let instruction = "The step \"Compute the numbers\" failed with: invalid_input: query `facts`: Binder Error: \
                           Referenced column \"campaign\" not found in FROM clause! Please fix this step.";
        let note = repair_note(instruction, FLOW, &files()).unwrap();
        assert!(note.contains("step `numbers`"), "{note}");
        assert!(note.contains("`raw.csv`: \"storefront\", \"gmv\""), "{note}");
        assert!(note.contains("the rows of sheet \"Uplift Summary\", columns \"Campaign\", \"Total GMV\""), "{note}");
        assert!(note.contains("`per_brand`") && note.contains("The failing query is `facts`"), "{note}");
        assert!(note.contains("column \"campaign\" of the error"), "{note}");
        assert!(note.contains("only the columns of the tables and earlier queries in its own FROM"), "{note}");
        assert!(note.contains("must not come back unchanged"), "{note}");
    }

    #[test]
    fn other_errors_and_requests_get_no_note_and_each_kind_has_its_hint() {
        assert_eq!(repair_note("Hash the phone too", FLOW, &files()), None);
        assert_eq!(repair_note("failed with: structured_output: model output is empty", FLOW, &files()), None);
        for (error, expected) in [
            ("Ambiguous reference to column name \"storefront\"", "alias in every query"),
            ("Invalid Input Error: A table cannot be created from an unnamed struct", "struct with keys"),
            ("aggregate function calls cannot be nested", "earlier entry of `queries`"),
            ("Parser Error: syntax error at or near \",\"", "colon after each key"),
            ("Binder Error: Column \"x\" referenced that exists in the SELECT clause - but this column cannot be referenced before it is defined", "same SELECT"),
        ] {
            let note = repair_note(&format!("failed with: Binder Error: {error}"), FLOW, &files()).unwrap();
            assert!(note.contains(expected), "{error}: {note}");
        }
    }
}
