//! The number check of a narrative must know which entity each number belongs to.
//!
//! The grounding check of a model step passes a number that is in the facts, wherever the text puts
//! it. A report with an entry per country, segment or campaign says "Indonesia: 11,359 orders" with
//! the number of another country and the check cannot tell: the figure is in the data. The engine
//! has `grounding.attribution` for this (a number must stand next to the entity that holds it), and
//! the report guide asks for it, but a draft that leaves it out is a valid draft. This check sends
//! it back when the facts the step is grounded on hold a list of entities and the step has no
//! `attribution`. It is waivable and soft ([`super::waivers`]): a step whose lists are not entities
//! (a list of dates) is not stuck, and the person is told the check was given up.

use std::sync::OnceLock;

use regex::Regex;
use serde_json::Value as Json;

use super::sql_checks::sql_texts;

/// `'stores': list(v ORDER BY ...)`, `'stores': coalesce(list(v ...), [])` (how the app writes a list), `'stores': (SELECT list({...} ...) FROM ...)`: a key of the facts
/// that is a list of rows, with the name the rows go by when the list is of a whole row (`v`). A list of
/// cell lists (`list(json_array(...))`) is a table, not entities.
fn list_key() -> Option<&'static Regex> {
    static PATTERN: OnceLock<Option<Regex>> = OnceLock::new();
    PATTERN
        .get_or_init(|| {
            Regex::new(r#"(?is)'(\w+)'\s*:\s*(?:coalesce\s*\(\s*)?\(?\s*(?:select\s+)?list\(\s*(?:(\{)|([a-z_]\w*)\s*(?:order\b|\)))"#).ok()
        })
        .as_ref()
}

/// Whether `name` is a table or an alias of a table in `sql` (`FROM per_country`, `FROM vs_target v`): a
/// list of it is a list of rows, where a list of a column (`list(Campaign ...)`) is a list of texts.
fn is_row_name(sql: &str, name: &str) -> bool {
    let name = regex::escape(name);
    Regex::new(&format!(r"(?i)\b(?:from|join)\s+(?:\w+\s+(?:as\s+)?)?{name}\b"))
        .is_ok_and(|pattern| pattern.is_match(sql))
}

/// The keys of the facts of `step` that are lists of rows (entities), from its closing `sql`.
pub(super) fn entity_lists(step: &Json) -> Vec<String> {
    let Some(pattern) = list_key() else { return Vec::new() };
    let Some(closing) = step.get("sql").and_then(Json::as_str) else { return Vec::new() };
    let mut keys: Vec<String> = Vec::new();
    for found in pattern.captures_iter(closing) {
        let of_rows = found.get(2).is_some() || found.get(3).is_some_and(|name| is_row_name(closing, name.as_str()));
        let key = found[1].to_owned();
        if of_rows && !keys.contains(&key) {
            keys.push(key);
        }
    }
    keys
}

/// The step ids a grounding reads its facts from (`facts: [[numbers, data, value]]`).
fn fact_steps(grounding: &Json) -> Vec<String> {
    grounding
        .get("facts")
        .and_then(Json::as_array)
        .into_iter()
        .flatten()
        .filter_map(|selector| selector.as_array()?.first()?.as_str().map(str::to_owned))
        .collect()
}

/// The problem to send back when a grounded model step reads facts with lists of entities and its
/// grounding has no `attribution`.
pub(super) fn attribution_problem(flow_yaml: &str) -> Option<String> {
    let document: Json = serde_saphyr::from_str(flow_yaml).ok()?;
    let nodes = document.pointer("/graph/nodes")?.as_array()?;
    let mut problems = Vec::new();
    for node in nodes.iter().filter(|node| node.get("type").and_then(Json::as_str) == Some("llm")) {
        let Some(grounding) = node.get("grounding").filter(|grounding| grounding.is_object()) else { continue };
        if grounding.get("attribution").is_some_and(|attribution| !attribution.is_null()) {
            continue;
        }
        let step = node.get("id").and_then(Json::as_str).unwrap_or("?");
        for source in fact_steps(grounding) {
            let Some(facts) =
                nodes.iter().find(|candidate| candidate.get("id").and_then(Json::as_str) == Some(&source))
            else {
                continue;
            };
            if sql_texts(facts).is_empty() {
                continue;
            }
            let lists = entity_lists(facts);
            if !lists.is_empty() {
                let listed = lists.iter().map(|key| format!("`{key}`")).collect::<Vec<_>>().join(", ");
                problems.push(format!(
                    "step `{step}` is grounded on the facts of `{source}`, whose {listed} {} a list of entities, and its \
                     grounding has no `attribution`",
                    if lists.len() == 1 { "is" } else { "are" }
                ));
            }
        }
    }
    (!problems.is_empty()).then(|| {
        format!(
            "{}. Without it a figure of one entity written next to another (Indonesia's orders under Vietnam) passes the \
             number check, because it is in the data. Add `attribution: {{ entities: [{{ from: [<facts step>, data, value, \
             <list key>], label: <key of each row that names it> }}] }}` to the grounding, one entry for each list of \
             entities (countries, stores, brands, segments, campaigns); a total of all of them is a `groups` word",
            problems.join("; ")
        )
    })
}

#[cfg(test)]
mod tests;
