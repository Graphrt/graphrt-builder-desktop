//! `UNNEST(rows)` over the blocks of a sheet.
//!
//! The facts of `excel-csv.extract_blocks` give a table with one row per block: `name`, `columns` and `rows`, the
//! last two as JSON text. The fourteenth round's p1 wrote `FROM crm f, UNNEST(f.rows) AS t(j)` over it. DuckDB
//! binds that only when it runs ("UNNEST requires a single list as input"), and the build passed every check:
//! the first run of the agent failed. The text is read as JSON (`from_json(rows, '["JSON"]')`), the way the
//! app's own queries read it, and this check sends the model back with that pattern before the build ends.

use std::sync::OnceLock;

use regex::Regex;
use serde_json::Value as Json;

use super::file_reads::plain_sql;

fn unnest_of_rows() -> Option<&'static Regex> {
    static PATTERN: OnceLock<Option<Regex>> = OnceLock::new();
    PATTERN.get_or_init(|| Regex::new(r#"\bunnest\s*\(\s*(?:\w+\s*\.\s*)?"?(?:rows|columns)"?\s*\)"#).ok()).as_ref()
}

/// The ids of the steps that read the facts of an `excel-csv.extract_blocks` step as a table.
fn block_tables(nodes: &[Json], step: &Json) -> Vec<String> {
    let blocks: Vec<&str> = nodes
        .iter()
        .filter(|node| node.get("type").and_then(Json::as_str) == Some("excel-csv.extract_blocks"))
        .filter_map(|node| node.get("id")?.as_str())
        .collect();
    step.get("tables")
        .and_then(Json::as_object)
        .into_iter()
        .flatten()
        .filter(|(_, spec)| {
            spec.get("rows")
                .and_then(Json::as_str)
                .is_some_and(|rows| blocks.iter().any(|id| rows.contains(&format!("{{{{#{id}.data.facts#}}}}"))))
        })
        .map(|(name, _)| name.clone())
        .collect()
}

/// The problem to send back when a SQL unnests the `rows` or `columns` of a table made of sheet blocks.
pub(super) fn unnest_problem(flow_yaml: &str) -> Option<String> {
    let document: Json = serde_saphyr::from_str(flow_yaml).ok()?;
    let nodes = document.pointer("/graph/nodes")?.as_array()?;
    let pattern = unnest_of_rows()?;
    let mut found: Vec<String> = Vec::new();
    for step in nodes.iter().filter(|node| node.get("type").and_then(Json::as_str) == Some("duckdb.query")) {
        let tables = block_tables(nodes, step);
        if tables.is_empty() {
            continue;
        }
        let id = step.get("id").and_then(Json::as_str).unwrap_or("?");
        let queries = step.get("queries").and_then(Json::as_array).into_iter().flatten();
        let named = queries.filter_map(|query| Some((query.get("name")?.as_str()?, query.get("sql")?.as_str()?)));
        let closing = step.get("sql").and_then(Json::as_str).map(|sql| ("its closing `sql`", sql));
        for (place, sql) in named.chain(closing) {
            let plain = plain_sql(sql);
            if pattern.is_match(&plain) && tables.iter().any(|table| plain.contains(&table.to_lowercase())) {
                found.push(format!(
                    "{} of step `{id}`",
                    if place.starts_with("its") { place.to_owned() } else { format!("query `{place}`") }
                ));
            }
        }
    }
    (!found.is_empty()).then(|| {
        format!(
            "{} unnests `rows` (or `columns`) of a table made of sheet blocks. In those tables `rows` and `columns` are JSON \
             text, not a list, so DuckDB fails when the agent runs (\"UNNEST requires a single list as input\"). Read them as \
             JSON: `unnest(from_json(rows, '[\"JSON\"]'))` and `json_extract_string(j, '$.\"Column name\"')` for a value, or \
             `json_extract(rows, '$[' || (i - 1) || ']')` with `i` from `range(1, json_array_length(rows) + 1)`",
            found.join(", ")
        )
    })
}

#[cfg(test)]
mod tests;
