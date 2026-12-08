//! A big file is read for the columns the queries use, nothing else.
//!
//! The twelfth retest read a Parquet export with every column and only hashed the personal ones: the
//! columns nobody asked for (names, addresses, free text that can hold an email) were still in the
//! table the SQL sees. The reference lists the columns it needs (`columns:`), and the personal data
//! in the others never reaches a query. The duckdb plugin has that allowlist as `keep_columns` since
//! 1.1.0. The builder does not ask the model to list columns (a model that is sent back for it
//! rewrites more than it was asked): the app reads the SQL of the step, keeps the columns of the file
//! the SQL names (and the hashed ones), and writes `keep_columns` itself. A step that reads the table
//! with `SELECT *` keeps every column, as the person's SQL says.
//!
//! Only a Parquet file, or a file with more than [`WIDE`] columns, and only when the catalog's duckdb
//! offers `keep_columns`: with an older plugin the field would be refused.

use std::sync::OnceLock;

use regex::Regex;
use serde_json::{json, Value as Json};

use super::example_inputs::start_input_of;
use super::file_reads;
use super::file_structure::ExampleFileInfo;
use super::input_files::file_of_input;
use super::sql_checks::sql_texts;

/// A file with more columns than this is read through an allowlist.
const WIDE: usize = 10;

/// Whether the catalog's `duckdb.query` has the `keep_columns` field.
fn catalog_offers_keep_columns() -> bool {
    crate::plugins::catalog_config_schema("duckdb.query")
        .is_some_and(|schema| schema.to_string().contains("keep_columns"))
}

/// `SELECT *` or `SELECT t.*` in a SQL text without literals: every column, as the person's SQL says.
fn selects_everything(plain: &str) -> bool {
    static PATTERN: OnceLock<Option<Regex>> = OnceLock::new();
    PATTERN
        .get_or_init(|| Regex::new(r"\bselect\s+(?:distinct\s+)?(?:\w+\.)?\*|\bcolumns\s*\(").ok())
        .as_ref()
        .is_some_and(|pattern| pattern.is_match(plain))
}

fn names_of(value: Option<&Json>) -> Vec<String> {
    value
        .and_then(Json::as_array)
        .map(|list| list.iter().filter_map(|name| name.as_str().map(str::to_owned)).collect())
        .unwrap_or_default()
}

/// `flow_yaml` with `keep_columns` on each file table of a wide file whose step reads only some of its columns.
pub(super) fn add_keep_columns(flow_yaml: String, files: &[ExampleFileInfo]) -> String {
    if files.is_empty() || !catalog_offers_keep_columns() {
        return flow_yaml;
    }
    let Ok(Json::Object(mut document)) = serde_saphyr::from_str::<Json>(&flow_yaml) else { return flow_yaml };
    let Some(nodes) = document.get("graph").and_then(|graph| graph.get("nodes")).and_then(Json::as_array).cloned()
    else {
        return flow_yaml;
    };
    let mut changed = 0;
    for (index, node) in nodes.iter().enumerate() {
        if node.get("type").and_then(Json::as_str) != Some("duckdb.query") {
            continue;
        }
        let Some(tables) = node.get("tables").and_then(Json::as_object) else { continue };
        let plain = sql_texts(node).into_iter().map(file_reads::plain_sql).collect::<Vec<_>>().join("\n");
        if plain.trim().is_empty() || selects_everything(&plain) {
            continue;
        }
        let mut kept_for: Vec<(String, Vec<String>)> = Vec::new();
        for (name, spec) in tables {
            if spec.get("keep_columns").is_some() {
                continue;
            }
            let Some(input) = spec.get("path").and_then(Json::as_str).and_then(start_input_of) else { continue };
            let Some(file) = file_of_input(&nodes, input, files) else { continue };
            let wide = file.name.to_lowercase().ends_with(".parquet") || file.columns.len() > WIDE;
            if !wide {
                continue;
            }
            let hashed = names_of(spec.get("hash_columns"));
            let dropped = names_of(spec.get("drop_columns"));
            let kept: Vec<String> = file
                .columns
                .iter()
                .filter(|column| {
                    !dropped.iter().any(|gone| gone.eq_ignore_ascii_case(column))
                        && (file_reads::mentions(&plain, column)
                            || hashed.iter().any(|hash| hash.eq_ignore_ascii_case(column)))
                })
                .cloned()
                .collect();
            if !kept.is_empty() && kept.len() < file.columns.len() {
                kept_for.push((name.clone(), kept));
            }
        }
        for (name, kept) in kept_for {
            if let Some(spec) = document
                .get_mut("graph")
                .and_then(|graph| graph.get_mut("nodes"))
                .and_then(Json::as_array_mut)
                .and_then(|list| list.get_mut(index))
                .and_then(|step| step.get_mut("tables"))
                .and_then(|tables| tables.get_mut(&name))
                .and_then(Json::as_object_mut)
            {
                spec.insert("keep_columns".to_owned(), json!(kept));
                changed += 1;
            }
        }
    }
    if changed == 0 {
        return flow_yaml;
    }
    match serde_saphyr::to_string(&Json::Object(document)) {
        Ok(yaml) => {
            log::info!("{changed} table(s) of wide files were limited to the columns their SQL reads");
            yaml
        }
        Err(error) => {
            log::warn!("could not write the document back after adding keep_columns: {error}");
            flow_yaml
        }
    }
}

/// A hashed column is in the allowlist: `flow_yaml` with the `hash_columns` of each table added to its
/// `keep_columns` when the model wrote its own list and left them out.
///
/// The duckdb plugin refuses a table whose `hash_columns` names a column its `keep_columns` does not keep (round 18:
/// a step added in a chat change copied the hashed names and listed only the columns its SQL reads, and the run failed
/// before any model was called). The two lists do not contradict each other: the person asked for the column to be
/// hashed, not dropped, and a hashed value is no personal data, so the column stays in the allowlist as its hash.
pub(super) fn keep_hashed_columns(flow_yaml: String) -> String {
    let Ok(Json::Object(mut document)) = serde_saphyr::from_str::<Json>(&flow_yaml) else { return flow_yaml };
    let Some(nodes) = document.get_mut("graph").and_then(|graph| graph.get_mut("nodes")).and_then(Json::as_array_mut)
    else {
        return flow_yaml;
    };
    let mut added = 0;
    for node in nodes.iter_mut() {
        if node.get("type").and_then(Json::as_str) != Some("duckdb.query") {
            continue;
        }
        let Some(tables) = node.get_mut("tables").and_then(Json::as_object_mut) else { continue };
        for spec in tables.values_mut() {
            let hashed = names_of(spec.get("hash_columns"));
            let Some(kept) = spec.get_mut("keep_columns").and_then(Json::as_array_mut) else { continue };
            for name in hashed {
                if !kept.iter().any(|known| known.as_str().is_some_and(|known| known.eq_ignore_ascii_case(&name))) {
                    kept.push(Json::String(name));
                    added += 1;
                }
            }
        }
    }
    if added == 0 {
        return flow_yaml;
    }
    match serde_saphyr::to_string(&Json::Object(document)) {
        Ok(yaml) => {
            log::info!("{added} hashed column(s) were added to the keep_columns of their tables");
            yaml
        }
        Err(error) => {
            log::warn!("could not write the document back after keeping the hashed columns: {error}");
            flow_yaml
        }
    }
}

/// The problem to send back when a file table lists (in `keep_columns`, `hash_columns` or `drop_columns`) a column its
/// file does not have: the step, the table, the column and the columns the file has. `None` when every listed column
/// exists, or the file's columns are not known. The query would fail with a binder error when it runs.
pub(super) fn listed_columns_problem(flow_yaml: &str, files: &[ExampleFileInfo]) -> Option<String> {
    if files.is_empty() {
        return None;
    }
    let document: Json = serde_saphyr::from_str(flow_yaml).ok()?;
    let nodes = document.pointer("/graph/nodes")?.as_array()?;
    let mut problems = Vec::new();
    for node in nodes.iter().filter(|node| node.get("type").and_then(Json::as_str) == Some("duckdb.query")) {
        let id = node.get("id").and_then(Json::as_str).unwrap_or("?");
        let Some(tables) = node.get("tables").and_then(Json::as_object) else { continue };
        for (name, spec) in tables {
            let Some(input) = spec.get("path").and_then(Json::as_str).and_then(start_input_of) else { continue };
            let Some(file) = file_of_input(nodes, input, files) else { continue };
            if file.columns.is_empty() {
                continue;
            }
            for field in ["keep_columns", "hash_columns", "drop_columns"] {
                let missing: Vec<String> = names_of(spec.get(field))
                    .into_iter()
                    .filter(|column| !file.columns.iter().any(|known| known.trim().eq_ignore_ascii_case(column.trim())))
                    .collect();
                if missing.is_empty() {
                    continue;
                }
                let available: Vec<String> = file.columns.iter().map(|column| format!("`{column}`")).collect();
                problems.push(format!(
                    "step `{id}`, table `{name}`: `{field}` names {} which the file `{}` does not have, and the \
                     query would fail when it runs; the columns of that file are {}. Use only those, written as \
                     they are",
                    missing.iter().map(|column| format!("`{column}`")).collect::<Vec<_>>().join(", "),
                    file.name,
                    available.join(", ")
                ));
            }
        }
    }
    (!problems.is_empty()).then(|| problems.join("; "))
}

#[cfg(test)]
mod tests;
