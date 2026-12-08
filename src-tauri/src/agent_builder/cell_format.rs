//! The cells of a deck table are numbers: the fill gives them the format of the template cell.
//!
//! The twelfth retest filled a table with `45043.47`, `2600` and `0.348%` in one column: the deck had
//! `$45,043`, `2,600` and `0.35%`. `pptx-template.fill` formats a number like the cell it replaces
//! (prefix, decimals, thousands, a percentage from a ratio, half-up rounding), so the cells have to
//! reach it as numbers. A query that builds them as text (`printf`, `round(x) || '%'`) takes the
//! format out of the template's hands, and the deck says a different thing in each column. This
//! check sends back a step whose output a deck fill reads when its SQL formats numbers as text; it is
//! waivable and soft ([`super::waivers`]).
//!
//! What counts as formatting is a list of patterns in `cell_format.yaml`.

use std::sync::OnceLock;

use regex::Regex;
use serde::Deserialize;
use serde_json::Value as Json;

use super::sql_checks::sql_texts;

const PATTERNS: &str = include_str!("cell_format.yaml");
const FILL: &str = "pptx-template.fill";

#[derive(Debug, Deserialize)]
struct Patterns {
    patterns: Vec<Pattern>,
}

#[derive(Debug, Deserialize)]
struct Pattern {
    name: String,
    regex: String,
}

fn patterns() -> &'static [(String, Regex)] {
    static COMPILED: OnceLock<Vec<(String, Regex)>> = OnceLock::new();
    COMPILED
        .get_or_init(|| match serde_saphyr::from_str::<Patterns>(PATTERNS) {
            Ok(parsed) => parsed
                .patterns
                .into_iter()
                .filter_map(|pattern| Regex::new(&format!("(?i){}", pattern.regex)).ok().map(|re| (pattern.name, re)))
                .collect(),
            Err(error) => {
                log::error!("cell_format.yaml is not valid: {error}");
                Vec::new()
            }
        })
        .as_slice()
}

/// The ids of the steps a fill step's `values` read: `{{#deck_tables.data.value#}}`.
fn steps_read_by_fills(nodes: &[Json]) -> Vec<String> {
    let Ok(reference) = Regex::new(r"\{\{#(\w+)\.") else { return Vec::new() };
    let mut found: Vec<String> = Vec::new();
    for fill in nodes.iter().filter(|node| node.get("type").and_then(Json::as_str) == Some(FILL)) {
        let values = fill.get("values").map(Json::to_string).unwrap_or_default();
        for caught in reference.captures_iter(&values) {
            if !found.contains(&caught[1].to_owned()) {
                found.push(caught[1].to_owned());
            }
        }
    }
    found
}

/// The problem to send back when a step a deck fill reads formats numbers as text in its SQL.
pub(super) fn text_cells_problem(flow_yaml: &str) -> Option<String> {
    let document: Json = serde_saphyr::from_str(flow_yaml).ok()?;
    let nodes = document.pointer("/graph/nodes")?.as_array()?;
    let read = steps_read_by_fills(nodes);
    let mut found: Vec<String> = Vec::new();
    for node in nodes.iter().filter(|node| node.get("type").and_then(Json::as_str) == Some("duckdb.query")) {
        let Some(id) = node.get("id").and_then(Json::as_str).filter(|id| read.iter().any(|step| step == id)) else {
            continue;
        };
        let sql = sql_texts(node).join("\n");
        let names: Vec<&str> =
            patterns().iter().filter(|(_, regex)| regex.is_match(&sql)).map(|(name, _)| name.as_str()).collect();
        if !names.is_empty() {
            found.push(format!("step `{id}` ({})", names.join(", ")));
        }
    }
    (!found.is_empty()).then(|| {
        format!(
            "{} write numbers as text for a deck table. The deck fill gives a number the format of the template cell it \
             replaces ($1,844, 14.20%, 7x), with a percentage written from a ratio (0.142) and half-up rounding, so its \
             cells have to be numbers: take the formatting out of the SQL (no `printf`, no `|| '%'`, no currency text) \
             and give each cell as a number, a ratio for a percentage. Text goes in only where the template cell holds text",
            found.join("; ")
        )
    })
}

#[cfg(test)]
mod tests;
