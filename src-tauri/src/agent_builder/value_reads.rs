//! A step reads `.value` of a query that selects several columns, and gets the first column.
//!
//! The fourteenth round's report step was told `Facts: {{#numbers.data.results.deck_tables.value#}}`. The query
//! selected the counts, the countries, the segments and the campaigns as columns of one row, and `value` of a
//! result is the first column of its first row: the model was told "5" as the facts, answered that the facts
//! were missing, and the report went out empty. A result read as `.value` has one column (a struct made with
//! `SELECT {...} AS facts`); a query of several columns is read as `.row`, the whole first row.

use std::sync::OnceLock;

use regex::Regex;
use serde_json::Value as Json;

use super::file_reads::plain_sql;

/// How many items the last top-level `SELECT` of `sql` has (commas at depth 0 before its `FROM`, plus one).
pub(super) fn select_width(sql: &str) -> usize {
    let plain = plain_sql(sql);
    let chars: Vec<char> = plain.chars().collect();
    let mut depth = 0i32;
    let mut index = 0;
    let mut last_select: Option<usize> = None;
    while index < chars.len() {
        match chars[index] {
            '(' | '[' | '{' => depth += 1,
            ')' | ']' | '}' => depth -= 1,
            _ => {}
        }
        if depth == 0 && starts_word(&chars, index, "select") {
            last_select = Some(index + "select".len());
        }
        index += 1;
    }
    let Some(start) = last_select else { return 1 };
    let mut depth = 0i32;
    let mut width = 1;
    let mut index = start;
    while index < chars.len() {
        match chars[index] {
            '(' | '[' | '{' => depth += 1,
            ')' | ']' | '}' => depth -= 1,
            ',' if depth == 0 => width += 1,
            _ => {}
        }
        if depth == 0 && starts_word(&chars, index, "from") {
            break;
        }
        index += 1;
    }
    width
}

fn starts_word(chars: &[char], at: usize, word: &str) -> bool {
    let end = at + word.len();
    end <= chars.len()
        && chars[at..end].iter().collect::<String>() == word
        && (at == 0 || !(chars[at - 1].is_alphanumeric() || chars[at - 1] == '_'))
        && chars.get(end).is_none_or(|next| !(next.is_alphanumeric() || *next == '_'))
}

fn reference() -> Option<&'static Regex> {
    static PATTERN: OnceLock<Option<Regex>> = OnceLock::new();
    PATTERN.get_or_init(|| Regex::new(r"\{\{#(\w+)\.data\.(?:results\.(\w+)\.)?value#\}\}").ok()).as_ref()
}

/// The problem to send back when a step reads `.value` of a result that has more than one column.
pub(super) fn wide_value_problem(flow_yaml: &str) -> Option<String> {
    let document: Json = serde_saphyr::from_str(flow_yaml).ok()?;
    let nodes = document.pointer("/graph/nodes")?.as_array()?;
    let pattern = reference()?;
    let mut found: Vec<String> = Vec::new();
    for node in nodes {
        let reader = node.get("id").and_then(Json::as_str).unwrap_or("?");
        let text = node.to_string();
        for caught in pattern.captures_iter(&text) {
            let source = &caught[1];
            let Some(step) = nodes
                .iter()
                .find(|candidate| candidate.get("id").and_then(Json::as_str) == Some(source))
                .filter(|candidate| candidate.get("type").and_then(Json::as_str) == Some("duckdb.query"))
            else {
                continue;
            };
            let (sql, name) = match caught.get(2) {
                Some(query) => (
                    step.get("queries")
                        .and_then(Json::as_array)
                        .into_iter()
                        .flatten()
                        .find(|candidate| candidate.get("name").and_then(Json::as_str) == Some(query.as_str()))
                        .and_then(|candidate| candidate.get("sql")?.as_str()),
                    format!("{source}.data.results.{}", query.as_str()),
                ),
                None => (step.get("sql").and_then(Json::as_str), format!("{source}.data")),
            };
            let Some(width) = sql.map(select_width).filter(|width| *width > 1) else { continue };
            let entry = format!(
                "step `{reader}` reads `{{{{#{name}.value#}}}}`, which is the first column only of a result that selects {width} columns"
            );
            if !found.contains(&entry) {
                found.push(entry);
            }
        }
    }
    (!found.is_empty()).then(|| {
        format!(
            "{}. `value` of a result is its first column, so the step is told one number and not the facts. Read the whole \
             first row as `{{{{#<step>.data.results.<query>.row#}}}}` (`.row` for the closing `sql`: `{{{{#<step>.data.row#}}}}`), \
             or select one struct, `SELECT {{...}} AS facts`, and keep `.value`",
            found.join("; ")
        )
    })
}

#[cfg(test)]
mod tests;
