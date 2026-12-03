//! The query that splits a block-layout sheet, added by the app.
//!
//! A summary tab made of blocks (the header comes back for every brand or store, then a row
//! naming the block and rows of labels such as Email and WA) cannot be filtered by label:
//! models wrote SQL that found no block, joined the wrong rows or used a column the sheet does
//! not have, and the run ended with empty facts or a binder error. The split is the same for
//! every such sheet, so the app writes it: for each `duckdb.query` table that reads the rows of
//! a block sheet, a query `<table>_blocks` is put first in `queries`, and the model's SQL reads
//! it (the structure note of the sheet says so).

use serde_json::{json, Value as Json};

use super::file_structure::ExampleFileInfo;

/// Quotes `name` as a SQL identifier.
fn identifier(name: &str) -> String {
    format!("\"{}\"", name.replace('"', "\"\""))
}

/// Quotes `text` as a SQL string.
fn string(text: &str) -> String {
    format!("'{}'", text.replace('\'', "''"))
}

/// The SQL of `<table>_blocks`: every row below a header gets `block` (which header it follows),
/// `storefront` (the name its block's first row holds in `first_column`), `pos` (its place in the
/// block) and `channel` (`Total` for the first row, else the row's own label). Header rows that
/// repeat are left out.
fn blocks_sql(table: &str, first_column: &str) -> String {
    let column = identifier(first_column);
    let header = string(first_column);
    format!(
        "WITH numbered AS (SELECT *, row_number() OVER () AS rn FROM {table}), \
         blocks AS (SELECT *, count(*) FILTER (WHERE {column} = {header}) OVER (ORDER BY rn) AS block FROM numbered), \
         labelled AS (SELECT *, first_value({column}) OVER (PARTITION BY block ORDER BY rn) AS storefront, \
         row_number() OVER (PARTITION BY block ORDER BY rn) AS pos FROM blocks WHERE {column} <> {header}) \
         SELECT * EXCLUDE (rn), CASE WHEN pos = 1 THEN 'Total' ELSE {column} END AS channel FROM labelled ORDER BY block, pos"
    )
}

/// The sheet a `rows` table of a `duckdb.query` reads: the `sheet` of the `excel-csv.read` step
/// named in `{{#<step>.data.rows#}}`.
fn sheet_of_rows(spec: &Json, nodes: &[Json]) -> Option<String> {
    let step = spec.get("rows")?.as_str()?.trim().strip_prefix("{{#")?.split('.').next()?.to_owned();
    let read = nodes.iter().find(|node| node.get("id").and_then(Json::as_str) == Some(step.as_str()))?;
    if read.get("type").and_then(Json::as_str) != Some("excel-csv.read") {
        return None;
    }
    Some(read.get("sheet")?.as_str()?.trim().to_owned())
}

/// `flow_yaml` with the `header_row` of each `excel-csv.read` step set to the row that holds the
/// column names of the sheet it reads (from the structure of the attached workbooks): a model
/// left it at 1 for a sheet with a title above the header, so the title became the column names
/// and every column the SQL named was missing. Not changed for a step with a `range`, a templated
/// sheet, a sheet no attached workbook has or one that two workbooks have with other rows.
pub(super) fn set_header_rows(flow_yaml: String, files: &[ExampleFileInfo]) -> String {
    let rows: Vec<(&str, usize)> =
        files.iter().flat_map(|file| &file.header_rows).map(|header| (header.sheet.as_str(), header.row)).collect();
    if rows.is_empty() {
        return flow_yaml;
    }
    let Ok(Json::Object(mut document)) = serde_saphyr::from_str::<Json>(&flow_yaml) else { return flow_yaml };
    let Some(nodes) = document.get_mut("graph").and_then(|graph| graph.get_mut("nodes")).and_then(Json::as_array_mut)
    else {
        return flow_yaml;
    };
    let mut changed = 0;
    for node in nodes.iter_mut().filter(|node| node.get("type").and_then(Json::as_str) == Some("excel-csv.read")) {
        if node.get("range").is_some() {
            continue;
        }
        let Some(sheet) = node.get("sheet").and_then(Json::as_str).map(|sheet| sheet.trim().to_owned()) else {
            continue;
        };
        let mut wanted = rows.iter().filter(|(name, _)| *name == sheet).map(|(_, row)| *row);
        let Some(row) = wanted.next() else { continue };
        if wanted.any(|other| other != row) {
            continue;
        }
        let written = node.get("header_row").and_then(Json::as_u64).unwrap_or(1);
        if written != row as u64 {
            node["header_row"] = json!(row);
            changed += 1;
        }
    }
    if changed == 0 {
        return flow_yaml;
    }
    match serde_saphyr::to_string(&Json::Object(document)) {
        Ok(yaml) => {
            log::info!("{changed} header_row(s) set to the header row of the attached sheet");
            yaml
        }
        Err(error) => {
            log::warn!("could not write the document back after setting header rows: {error}");
            flow_yaml
        }
    }
}

/// `flow_yaml` with a `<table>_blocks` query first in each `duckdb.query` that reads the rows of
/// a block sheet of `files`. Returned as it is when there is none to add, or it cannot be read.
pub(super) fn add_block_queries(flow_yaml: String, files: &[ExampleFileInfo]) -> String {
    let block_sheets: Vec<(&str, &str)> = files
        .iter()
        .flat_map(|file| &file.block_sheets)
        .map(|block| (block.sheet.as_str(), block.first_column.as_str()))
        .collect();
    if block_sheets.is_empty() {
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
    let mut added = 0;
    for node in nodes_mut.iter_mut().filter(|node| node.get("type").and_then(Json::as_str) == Some("duckdb.query")) {
        let Some(tables) = node.get("tables").and_then(Json::as_object) else { continue };
        let mut new_queries: Vec<Json> = Vec::new();
        for (table, spec) in tables {
            let Some(sheet) = sheet_of_rows(spec, &nodes) else { continue };
            let Some((_, first_column)) = block_sheets.iter().find(|(name, _)| *name == sheet) else { continue };
            let name = format!("{table}_blocks");
            let exists = node.get("queries").and_then(Json::as_array).is_some_and(|queries| {
                queries.iter().any(|query| query.get("name").and_then(Json::as_str) == Some(&name))
            });
            if !exists {
                new_queries.push(json!({ "name": name, "sql": blocks_sql(table, first_column) }));
            }
        }
        if new_queries.is_empty() {
            continue;
        }
        added += new_queries.len();
        let mut queries = new_queries;
        if let Some(existing) = node.get("queries").and_then(Json::as_array) {
            queries.extend(existing.iter().cloned());
        }
        node["queries"] = Json::Array(queries);
    }
    if added == 0 {
        return flow_yaml;
    }
    match serde_saphyr::to_string(&Json::Object(document)) {
        Ok(yaml) => {
            log::info!("{added} block query(ies) added for sheets of block layout");
            yaml
        }
        Err(error) => {
            log::warn!("could not write the document back after adding block queries: {error}");
            flow_yaml
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::agent_builder::file_structure::BlockSheet;

    fn files() -> Vec<ExampleFileInfo> {
        vec![ExampleFileInfo {
            name: "detail.xlsx".into(),
            block_sheets: vec![BlockSheet { sheet: "summary".into(), first_column: "DF / Type".into() }],
            ..ExampleFileInfo::default()
        }]
    }

    const DRAFT: &str = "graph:\n  nodes:\n    - id: read_summary\n      type: excel-csv.read\n      sheet: summary\n    - id: read_other\n      type: excel-csv.read\n      sheet: Other\n    - id: numbers\n      type: duckdb.query\n      tables:\n        summary: { rows: \"{{#read_summary.data.rows#}}\" }\n        other: { rows: \"{{#read_other.data.rows#}}\" }\n      queries:\n        - { name: mine, sql: SELECT 1 }\n      sql: SELECT 2\n";

    #[test]
    fn the_rows_of_a_block_sheet_get_a_blocks_query_first() {
        let mended = add_block_queries(DRAFT.to_owned(), &files());
        let document: Json = serde_saphyr::from_str(&mended).unwrap();
        let queries = document.pointer("/graph/nodes/2/queries").and_then(Json::as_array).unwrap();
        let names: Vec<&str> = queries.iter().filter_map(|query| query.get("name")?.as_str()).collect();
        assert_eq!(names, ["summary_blocks", "mine"]);
        let sql = queries[0]["sql"].as_str().unwrap();
        assert!(sql.contains("FROM summary)") && sql.contains("\"DF / Type\" = 'DF / Type'"), "{sql}");
        assert_eq!(add_block_queries(mended.clone(), &files()), mended, "added once");
    }

    #[test]
    fn a_header_row_is_set_to_the_row_of_the_attached_sheet() {
        let files = vec![ExampleFileInfo {
            name: "detail.xlsx".into(),
            header_rows: vec![crate::agent_builder::file_structure::HeaderRow { sheet: "summary".into(), row: 3 }],
            ..ExampleFileInfo::default()
        }];
        let mended = set_header_rows(DRAFT.to_owned(), &files);
        let document: Json = serde_saphyr::from_str(&mended).unwrap();
        assert_eq!(document.pointer("/graph/nodes/0/header_row"), Some(&json!(3)));
        assert_eq!(document.pointer("/graph/nodes/1/header_row"), None, "a sheet no file lists is left alone");
        assert_eq!(set_header_rows(mended.clone(), &files), mended);
    }

    #[test]
    fn drafts_without_a_block_sheet_are_left_alone() {
        assert_eq!(add_block_queries(DRAFT.to_owned(), &[]), DRAFT);
        let other = vec![ExampleFileInfo { name: "x.xlsx".into(), ..ExampleFileInfo::default() }];
        assert_eq!(add_block_queries(DRAFT.to_owned(), &other), DRAFT);
    }

    #[test]
    fn names_with_quotes_are_escaped() {
        let sql = blocks_sql("t", "Brand \"A\" it's");
        assert!(sql.contains("\"Brand \"\"A\"\" it's\"") && sql.contains("'Brand \"A\" it''s'"), "{sql}");
    }
}
