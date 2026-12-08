//! A step may only read what a `duckdb.query` step gives.
//!
//! A retest saw a report whose SQL step wrote its facts as a named query (`queries: [{ name:
//! facts, ... }]`) while the model step, the rule check and the deck all read
//! `compute_facts.data.value`. That path exists only for the step's own closing `sql`; a named
//! query's result is `data.results.facts.value`. The draft compiled, the run "succeeded", the
//! model got empty facts and the deck had no country rows. The shape of a `duckdb.query` result is
//! fixed by the plugin, so every read of it is compared with that shape here, before the run; the
//! trial run on the example files ([`super::dry_run`]) compares the same reads with what the
//! step really gave.
//!
//! The result of a `duckdb.query` step (plugin `duckdb`):
//! - `data.tables`: the names of the tables.
//! - `data.results.<name>`: one per named query, with `rows`, `row`, `value`, `columns`,
//!   `row_count` and `truncated`.
//! - with a closing `sql` (or `file`), the same fields directly in `data` (`data.value` is the
//!   first column of its first row: the facts object).

use std::collections::BTreeSet;

use serde_json::Value as Json;

use super::draft_audit::selectors_read;

/// What the result of one SQL query holds.
pub(super) const RESULT_FIELDS: &[&str] = &["rows", "row", "value", "columns", "row_count", "truncated"];

/// What the SQL step is written with.
struct SqlStep {
    id: String,
    /// The step has its own `sql` or `file`: its result has `data.value` and the other fields.
    closing: bool,
    queries: Vec<String>,
    /// The keys of the object the closing SQL selects, when it is an object literal.
    value_keys: Option<BTreeSet<String>>,
}

fn sql_steps(nodes: &[Json]) -> Vec<SqlStep> {
    nodes
        .iter()
        .filter(|node| node.get("type").and_then(Json::as_str) == Some("duckdb.query"))
        .filter_map(|node| {
            let closing_sql = node.get("sql").and_then(Json::as_str);
            let closing = closing_sql.is_some_and(|sql| !sql.trim().is_empty())
                || node.get("file").and_then(Json::as_str).is_some_and(|file| !file.trim().is_empty());
            let queries = node
                .get("queries")
                .and_then(Json::as_array)
                .map(|queries| {
                    queries
                        .iter()
                        .filter_map(|query| query.get("name").and_then(Json::as_str).map(str::to_owned))
                        .collect()
                })
                .unwrap_or_default();
            Some(SqlStep {
                id: node.get("id")?.as_str()?.to_owned(),
                closing,
                queries,
                value_keys: closing_sql.and_then(super::rule_facts::object_keys),
            })
        })
        .collect()
}

/// A message for the model when a step reads a path a `duckdb.query` step does not give, or `None`.
pub(super) fn reads_of_missing_sql_output(flow_yaml: &str) -> Option<String> {
    let document: Json = serde_saphyr::from_str(flow_yaml).ok()?;
    let nodes = document.pointer("/graph/nodes")?.as_array()?;
    let steps = sql_steps(nodes);
    // (message, readers), one message per distinct path.
    let mut problems: Vec<(String, Vec<String>)> = Vec::new();
    for node in nodes {
        let reader = node.get("id").and_then(Json::as_str).unwrap_or("?");
        for path in selectors_read(node) {
            let Some(step) = steps.iter().find(|step| path.first() == Some(&step.id) && step.id != reader) else {
                continue;
            };
            let Some(message) = path_problem(step, &path) else { continue };
            match problems.iter_mut().find(|(known, _)| *known == message) {
                Some((_, readers)) => {
                    if !readers.iter().any(|known| known == reader) {
                        readers.push(reader.to_owned());
                    }
                }
                None => problems.push((message, vec![reader.to_owned()])),
            }
        }
    }
    if problems.is_empty() {
        return None;
    }
    let sentences: Vec<String> = problems
        .into_iter()
        .map(|(message, readers)| {
            let readers = readers.iter().map(|id| format!("`{id}`")).collect::<Vec<_>>().join(", ");
            format!("{readers} read{} {message}", if readers.contains(',') { "" } else { "s" })
        })
        .collect();
    Some(sentences.join(". Also: "))
}

/// What is wrong with `path` (`[step, data, ...]`) as a read of `step`'s result, or `None`.
fn path_problem(step: &SqlStep, path: &[String]) -> Option<String> {
    if path.get(1).map(String::as_str) != Some("data") {
        return None;
    }
    let id = &step.id;
    let field = path.get(2)?;
    if field == "results" {
        if step.queries.is_empty() {
            return Some(format!(
                "`{id}.data.results...`, but `{id}` has no `queries`, so it gives no `results`. Read `{id}.data.value` \
                 (its closing `sql`), or write the SQL as a named query in `queries`"
            ));
        }
        let name = path.get(3)?;
        if !step.queries.contains(name) {
            return Some(format!(
                "`{id}.data.results.{name}`, but `{id}` has no query named `{name}` (it has {}). Read one of those",
                quoted(&step.queries)
            ));
        }
        if let Some(inner) = path.get(4).filter(|inner| !RESULT_FIELDS.contains(&inner.as_str())) {
            return Some(format!(
                "`{id}.data.results.{name}.{inner}`, but a query result has only {}. The facts object of a query is \
                 `.value`, its rows are `.rows`",
                quoted(RESULT_FIELDS)
            ));
        }
        return None;
    }
    if !RESULT_FIELDS.contains(&field.as_str()) {
        return None;
    }
    if !step.closing {
        let how = if step.queries.is_empty() {
            format!("Give `{id}` a closing `sql` (one SELECT), which is what `data.{field}` is")
        } else {
            format!(
                "`{id}` has the named queries {}: read the one that holds it as `{{{{#{id}.data.results.<name>.{field}#}}}}` \
                 (for the facts object that is `.value`), or move that SELECT into the step's own `sql`, which \
                 is what `data.{field}` is. Do the same in every step that reads it",
                quoted(&step.queries)
            )
        };
        return Some(format!(
            "`{id}.data.{field}`, but `{id}` has no closing `sql`, so there is no `data.{field}` and what it reads is \
             empty (the model gets no facts, a deck stays blank, a rule sees nothing). {how}"
        ));
    }
    if field == "value" {
        if let (Some(key), Some(keys)) = (path.get(3), &step.value_keys) {
            if key.parse::<usize>().is_err() && !keys.contains(key) {
                return Some(format!(
                    "`{id}.data.value.{key}`, but the SQL of `{id}` gives no `{key}` (it has {}). Read one of those, or \
                     add `'{key}': ...` to its SELECT",
                    quoted(keys)
                ));
            }
        }
    }
    None
}

fn quoted<'a>(names: impl IntoIterator<Item = &'a (impl AsRef<str> + 'a)>) -> String {
    names.into_iter().map(|name| format!("`{}`", name.as_ref())).collect::<Vec<_>>().join(", ")
}

// ---------------------------------------------------------------------------------------
// The same reads against what the steps gave on the example files
// ---------------------------------------------------------------------------------------

type Outputs = std::collections::HashMap<String, Json>;

/// Follows `path` (after the step id) in what a step gave: the first part that is not there, and
/// the names its parent has. `None` when it is all there, or a value on the way is not an object
/// or list (nothing more can be told then).
fn first_missing<'a>(given: &'a Json, path: &[String]) -> Option<(usize, Vec<&'a str>)> {
    let mut at = given;
    for (index, part) in path.iter().enumerate() {
        at = match at {
            Json::Object(fields) => match fields.get(part) {
                Some(next) => next,
                None => return Some((index, fields.keys().map(String::as_str).take(8).collect())),
            },
            Json::Array(items) => part.parse::<usize>().ok().and_then(|position| items.get(position))?,
            _ => return None,
        };
    }
    None
}

/// A message for the model when a step reads a part of a `duckdb.query` result that the step did
/// not give when it ran on the example files, or `None`.
pub(super) fn reads_missing_in_outputs(flow_yaml: &str, outputs: &Outputs) -> Option<String> {
    let document: Json = serde_saphyr::from_str(flow_yaml).ok()?;
    let nodes = document.pointer("/graph/nodes")?.as_array()?;
    let steps = sql_steps(nodes);
    let mut problems: Vec<(String, Vec<String>)> = Vec::new();
    for node in nodes {
        let reader = node.get("id").and_then(Json::as_str).unwrap_or("?");
        for path in selectors_read(node) {
            let Some(step) = steps.iter().find(|step| path.first() == Some(&step.id) && step.id != reader) else {
                continue;
            };
            let Some(given) = outputs.get(&step.id) else { continue };
            let Some((at, has)) = first_missing(given, &path[1..]) else { continue };
            let read = path[..at + 2].join(".");
            let message = format!(
                "`{read}`, but the step did not give it when it ran on your example files (there it has {})",
                if has.is_empty() { "nothing".to_owned() } else { quoted(&has) }
            );
            match problems.iter_mut().find(|(known, _)| *known == message) {
                Some((_, readers)) => {
                    if !readers.iter().any(|known| known == reader) {
                        readers.push(reader.to_owned());
                    }
                }
                None => problems.push((message, vec![reader.to_owned()])),
            }
        }
    }
    if problems.is_empty() {
        return None;
    }
    Some(
        problems
            .into_iter()
            .map(|(message, readers)| format!("{} {message}", readers_phrase(&readers)))
            .collect::<Vec<_>>()
            .join(". Also: "),
    )
}

/// A message for the model when a number check by entity (`grounding.attribution.entities`) points at a list
/// that came out empty or `null` on the example files. The run would stop with "expected a list of records or an
/// object of facts per entity, got null" (the fifteenth measure, p1): `list()` over no rows is `NULL`.
pub(super) fn attribution_entities_empty(flow_yaml: &str, outputs: &Outputs) -> Option<String> {
    let document: Json = serde_saphyr::from_str(flow_yaml).ok()?;
    let nodes = document.pointer("/graph/nodes")?.as_array()?;
    let mut found: Vec<String> = Vec::new();
    for node in nodes.iter().filter(|node| node.get("type").and_then(Json::as_str) == Some("llm")) {
        let reader = node.get("id").and_then(Json::as_str).unwrap_or("?");
        let entities = node.pointer("/grounding/attribution/entities").and_then(Json::as_array).into_iter().flatten();
        for entity in entities {
            let selector = entity.get("from").unwrap_or(entity).as_array();
            let Some(path) = selector.map(|parts| parts.iter().filter_map(Json::as_str).collect::<Vec<_>>()) else {
                continue;
            };
            let Some((step, rest)) = path.split_first() else { continue };
            let Some(given) = outputs.get(*step) else { continue };
            let value = rest.iter().try_fold(given, |current, key| current.get(*key));
            let empty = match value {
                None | Some(Json::Null) => true,
                Some(Json::Array(list)) => list.is_empty(),
                Some(Json::Object(object)) => object.is_empty(),
                Some(_) => false,
            };
            if empty {
                found.push(format!(
                    "step `{reader}` checks each number against the entities in `{}`, which came out empty (`null`) when the steps ran on your example files",
                    path.join(".")
                ));
            }
        }
    }
    (!found.is_empty()).then(|| {
        format!(
            "{}. The run stops there with \"expected a list of records or an object of facts per entity, got null\": `list()` over no rows is `NULL`. \
             Find why no row reaches the list (a filter on the month or the brand that keeps nothing, a join on a key the files spell \
             differently), and write it as `coalesce(list(...), [])` so a month with no rows is an empty list and not `NULL`",
            found.join("; ")
        )
    })
}

fn readers_phrase(readers: &[String]) -> String {
    let named = readers.iter().map(|id| format!("`{id}`")).collect::<Vec<_>>().join(", ");
    format!("{named} read{}", if readers.len() == 1 { "s" } else { "" })
}

/// A message for the model when a rule that guards empty facts raised its flag on the example
/// files: the facts it reads came out empty, whatever the person's data holds.
pub(super) fn empty_guard_raised(flow_yaml: &str, outputs: &Outputs) -> Option<String> {
    let document: Json = serde_saphyr::from_str(flow_yaml).ok()?;
    let nodes = document.pointer("/graph/nodes")?.as_array()?;
    let mut problems = Vec::new();
    for node in nodes.iter().filter(|node| node.get("type").and_then(Json::as_str) == Some("rule-check")) {
        let id = node.get("id").and_then(Json::as_str).unwrap_or("?");
        let Some(flags) = outputs.get(id).and_then(|given| given.get("flags")).and_then(Json::as_array) else {
            continue;
        };
        let rules = node.get("rules").and_then(Json::as_array).cloned().unwrap_or_default();
        for flag in flags {
            let Some(rule_id) = flag.get("rule").and_then(Json::as_str) else { continue };
            let guards = rules.iter().any(|rule| {
                rule.get("id").and_then(Json::as_str) == Some(rule_id) && super::rule_stop::is_empty_guard(rule)
            });
            if guards {
                let message: String =
                    flag.get("message").and_then(Json::as_str).unwrap_or_default().chars().take(160).collect();
                problems.push(format!(
                    "rule `{rule_id}` of `{id}` raises on your example files (\"{message}\"): the facts it reads came out \
                     empty. Find the cause in the SQL (a filter that matches no row, a month that does not fit the data, a \
                     query that is not the one the rule reads) or in the path the rule reads, and fix that, not the rule"
                ));
            }
        }
    }
    (!problems.is_empty()).then(|| problems.join("; "))
}

#[cfg(test)]
mod tests;
