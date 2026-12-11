//! Which scope (brand, store) each item (campaign) of the example files belongs to, read on this computer, for the
//! check that a one-brand report names no other brand's items (round 32's p2 put Pinewood's and Tidewater's campaigns
//! on the slides of Aurora Run). Nothing here reaches a model.

use std::collections::{BTreeSet, HashMap};

use serde_json::Value as Json;

use crate::agent_builder::file_structure::{ExampleFileInfo, ValueColumnKind};

/// Largest example file read for the map, in bytes; most rows read.
const MAX_BYTES: u64 = 50 * 1024 * 1024;
const MAX_ROWS: usize = 500_000;
/// Shortest item name looked for in a result: shorter ones (`EDM`) would be found inside other words.
const MIN_ITEM_CHARS: usize = 8;

/// The fields of one CSV line (double quotes and doubled quotes inside them understood).
pub(crate) fn fields(line: &str) -> Vec<String> {
    let mut fields = Vec::new();
    let mut current = String::new();
    let mut quoted = false;
    let mut characters = line.chars().peekable();
    while let Some(character) = characters.next() {
        match character {
            '"' if quoted && characters.peek() == Some(&'"') => {
                current.push('"');
                characters.next();
            }
            '"' => quoted = !quoted,
            ',' if !quoted => fields.push(std::mem::take(&mut current)),
            _ => current.push(character),
        }
    }
    fields.push(current);
    fields
}

/// Item name to its one scope, from the CSV files among `paths`: the first column whose header is one of `items`
/// and the first whose header is one of `scopes` (case ignored). An item seen with several scopes (an automation
/// flow of every brand) is left out.
pub(crate) fn item_scopes(paths: &[String], items: &[String], scopes: &[String]) -> HashMap<String, String> {
    let mut seen: HashMap<String, BTreeSet<String>> = HashMap::new();
    for path in paths {
        let path = std::path::Path::new(path.trim());
        let is_csv = path.extension().is_some_and(|extension| extension.eq_ignore_ascii_case("csv"));
        if !is_csv || path.metadata().map_or(true, |meta| meta.len() > MAX_BYTES) {
            continue;
        }
        let Ok(text) = std::fs::read_to_string(path) else { continue };
        let mut lines = text.lines();
        let Some(header) = lines.next() else { continue };
        let header: Vec<String> = fields(header).iter().map(|name| name.trim().to_lowercase()).collect();
        let column = |names: &[String]| {
            names.iter().find_map(|name| header.iter().position(|column| *column == name.to_lowercase()))
        };
        let (Some(item_column), Some(scope_column)) = (column(items), column(scopes)) else { continue };
        for line in lines.take(MAX_ROWS) {
            let row = fields(line);
            let (Some(item), Some(scope)) = (row.get(item_column), row.get(scope_column)) else { continue };
            let (item, scope) = (item.trim(), scope.trim());
            if item.chars().count() >= MIN_ITEM_CHARS && !scope.is_empty() {
                seen.entry(item.to_owned()).or_default().insert(scope.to_owned());
            }
        }
    }
    seen.into_iter()
        .filter_map(|(item, scopes)| (scopes.len() == 1).then(|| (item, scopes.into_iter().next().unwrap_or_default())))
        .collect()
}

/// Whether the agent covers one scope: a start input named like a scope column that takes one value (`brand`,
/// "Brand to cover"), or a request that names exactly one value of such a column ("brand Aurora Run").
pub(crate) fn covers_one_scope(flow_yaml: &str, request: &str, files: &[ExampleFileInfo], scopes: &[String]) -> bool {
    let scope_columns: Vec<_> = files
        .iter()
        .flat_map(|file| file.value_columns.iter())
        .filter(|column| column.kind == ValueColumnKind::Scope)
        .filter(|column| scopes.iter().any(|scope| column.column.trim_matches('"').eq_ignore_ascii_case(scope)))
        .collect();
    if scope_columns.is_empty() {
        return false;
    }
    let lowered = request.to_lowercase();
    let named: BTreeSet<&str> = scope_columns
        .iter()
        .flat_map(|column| column.values.iter())
        .filter(|value| !value.trim().is_empty() && lowered.contains(&value.to_lowercase()))
        .map(String::as_str)
        .collect();
    if named.len() == 1 {
        return true;
    }
    let Ok(document) = serde_saphyr::from_str::<Json>(flow_yaml) else { return false };
    let variables: Vec<Json> = document
        .pointer("/graph/nodes")
        .and_then(Json::as_array)
        .and_then(|nodes| nodes.iter().find(|node| node.get("type").and_then(Json::as_str) == Some("start")).cloned())
        .and_then(|start| start.get("variables").and_then(Json::as_array).cloned())
        .unwrap_or_default();
    variables.iter().any(|variable| {
        let name = variable.get("variable").and_then(Json::as_str).unwrap_or_default().to_lowercase();
        scopes.iter().any(|scope| name == scope.to_lowercase())
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_quoted_field_keeps_its_comma() {
        assert_eq!(fields(r#"a,"b, c","d ""e""""#), ["a", "b, c", "d \"e\""]);
    }
}
