//! A number that belongs to no one entry must not be told in every entry.
//!
//! A retest wrote the narrative per country (`attribution.entities` over `crm_per_country`) and
//! told the model to use `customers_per_segment` for the segments. That fact has no country
//! column: its numbers are the same whichever country they are written under, so the Indonesia and
//! the Philippines entries both held "1,608 unique customers". The number check passed, because
//! the number is in the data. The grain of each fact the narrative uses is in the SQL (the keys of
//! the objects the closing `SELECT { ... }` lists), so a fact told to the model next to an entry
//! per country that has no country key is sent back: split it by country, or tell the model it is
//! for the overall summary only.

use regex::Regex;
use serde_json::Value as Json;

use super::cross_source::entries;

/// Words in an instruction that say a fact is meant for the report as a whole, not for one entry.
const WHOLE_REPORT_WORDS: &[&str] = &[
    "overall",
    "summary",
    "all countries",
    "all markets",
    "all stores",
    "all brands",
    "combined",
    "in total",
    "keseluruhan",
    "ringkasan",
    "semua negara",
    "gabungan",
];

/// Column names that stand for a label of an entity (`country`), by the label the attribution uses.
fn grain_words(label: &str) -> Vec<String> {
    let label = label.trim().to_lowercase();
    let mut words = vec![label.clone()];
    let more: &[&str] = match label.as_str() {
        "country" | "negara" | "market" | "df" => &["country", "negara", "market", "df", "country_code", "iso_country"],
        "store" | "toko" | "outlet" => &["store", "toko", "outlet", "store_name"],
        "brand" | "merek" => &["brand", "merek", "brand_name"],
        _ => &[],
    };
    words.extend(more.iter().map(|word| (*word).to_owned()));
    words
}

/// The problem to send back when a model step writes one entry per entity and is told a fact that
/// has no key for that entity; `None` otherwise.
pub(super) fn fact_without_the_entry_key(flow_yaml: &str) -> Option<String> {
    let document: Json = serde_saphyr::from_str(flow_yaml).ok()?;
    let nodes = document.pointer("/graph/nodes")?.as_array()?;
    let mut problems = Vec::new();
    for model in nodes.iter().filter(|node| node.get("type").and_then(Json::as_str) == Some("llm")) {
        let prompt = prompt_text(model);
        for (label, step_id, query, entity_fact) in entity_facts(model, nodes, &prompt) {
            let Some(facts) = facts_of_query(nodes, &step_id, query.as_deref()) else { continue };
            let grain = grain_words(&label);
            let Some(entity_fields) = facts.iter().find(|(key, _)| *key == entity_fact).map(|(_, fields)| fields)
            else {
                continue;
            };
            // Only when the entity fact has the key itself: otherwise the grain is not known.
            if !entity_fields.iter().any(|field| grain.contains(&field.to_lowercase())) {
                continue;
            }
            for (key, fields) in &facts {
                if *key == entity_fact || fields.is_empty() || !is_told(&prompt, key) {
                    continue;
                }
                if fields.iter().any(|field| grain.contains(&field.to_lowercase())) || meant_for_the_whole(&prompt, key)
                {
                    continue;
                }
                let model_id = model.get("id").and_then(Json::as_str).unwrap_or("?");
                problems.push(format!(
                    "the model step `{model_id}` writes one entry per {label} and is told `{key}`, but `{key}` has no \
                     `{label}` key (its fields: {fields}), so its numbers are the same under every {label}: the entries \
                     would repeat one number for each. Add the {label} to `{key}` (select it and group by it, and put it \
                     in the fact's object as `'{label}': ...`), or write in the instruction that `{key}` is for the \
                     overall summary only",
                    fields = fields.iter().map(|field| format!("`{field}`")).collect::<Vec<_>>().join(", ")
                ));
            }
        }
    }
    problems.dedup();
    (!problems.is_empty()).then(|| problems.join("; "))
}

/// The facts a model step writes its entries from: `(label, step, query, fact)` for each entity of its
/// attribution; a step with no attribution that is told "one entry for each country" and reads facts with
/// a country key is read as an entry per country too (a retest wrote segment counts by segment only under
/// each country, with no attribution to tell the grain). `query` is the named query of a step of several
/// `queries` the facts come from.
fn entity_facts(model: &Json, nodes: &[Json], prompt: &str) -> Vec<(String, String, Option<String>, String)> {
    let mut found = Vec::new();
    for entity in model.pointer("/grounding/attribution/entities").and_then(Json::as_array).into_iter().flatten() {
        let Some(label) = entity.get("label").and_then(Json::as_str) else { continue };
        let Some(from) = entity.get("from").and_then(Json::as_array) else { continue };
        let path: Vec<&str> = from.iter().filter_map(Json::as_str).collect();
        // [step, data, value, key] or [step, data, results, query, value, key]: the step whose SQL builds
        // the facts, and the fact of the entities.
        match path.as_slice() {
            [step_id, "data", "value", entity_fact] => {
                found.push((label.to_owned(), (*step_id).to_owned(), None, (*entity_fact).to_owned()));
            }
            [step_id, "data", "results", query, "value", entity_fact] => found.push((
                label.to_owned(),
                (*step_id).to_owned(),
                Some((*query).to_owned()),
                (*entity_fact).to_owned(),
            )),
            _ => {}
        }
    }
    if !found.is_empty() {
        return found;
    }
    let Ok(per_entry) = Regex::new(r"\b(?:each|every|per|tiap|setiap)\s+(?:country|negara|market)\b") else {
        return found;
    };
    if !per_entry.is_match(prompt) {
        return found;
    }
    // `{{#step.data.value.key#}}`, `{{#step.data.value#}}` and the same through `results.<query>`.
    let Ok(reads) = Regex::new(r"\{\{#(\w+)\.data\.(?:results\.(\w+)\.)?value(?:\.(\w+))?#\}\}") else {
        return found;
    };
    let grain = grain_words("country");
    for capture in reads.captures_iter(prompt) {
        let (step_id, query) = (&capture[1], capture.get(2).map(|query| query.as_str()));
        let Some(facts) = facts_of_query(nodes, step_id, query) else { continue };
        let has_key = |key: &str| {
            facts.iter().any(|(fact, fields)| fact == key && fields.iter().any(|f| grain.contains(&f.to_lowercase())))
        };
        let keys: Vec<String> = match capture.get(3) {
            Some(key) => vec![key.as_str().to_owned()],
            None => facts.iter().map(|(fact, _)| fact.clone()).collect(),
        };
        for key in keys.into_iter().filter(|key| has_key(key)) {
            let entry = ("country".to_owned(), step_id.to_owned(), query.map(str::to_owned), key);
            if !found.contains(&entry) {
                found.push(entry);
            }
        }
    }
    found
}

/// The text the model is told: every message of its prompt.
fn prompt_text(model: &Json) -> String {
    let mut text = String::new();
    if let Some(messages) = model.get("prompt_template").and_then(Json::as_array) {
        for message in messages {
            if let Some(line) = message.get("text").and_then(Json::as_str) {
                text.push_str(line);
                text.push('\n');
            }
        }
    }
    text.to_lowercase()
}

/// Whether the prompt names the fact `key` (as a word, not a part of a longer name).
fn is_told(prompt: &str, key: &str) -> bool {
    let key = key.to_lowercase();
    prompt.match_indices(&key).any(|(at, found)| {
        let word = |character: Option<char>| character.is_some_and(|c| c.is_alphanumeric() || c == '_');
        let before = prompt[..at].chars().next_back();
        let after = prompt[at + found.len()..].chars().next();
        !word(before) && !word(after)
    })
}

/// Whether the sentence that names the fact says it is for the report as a whole.
fn meant_for_the_whole(prompt: &str, key: &str) -> bool {
    let key = key.to_lowercase();
    prompt
        .split(['.', '\n'])
        .filter(|sentence| sentence.contains(&key))
        .any(|sentence| WHOLE_REPORT_WORDS.iter().any(|word| sentence.contains(word)))
}

/// The facts a `duckdb.query` step builds: `(key, fields of the objects of its list)`. A fact that
/// is not a list of objects has no fields.
pub(super) fn facts_of(nodes: &[Json], step_id: &str) -> Option<Vec<(String, Vec<String>)>> {
    facts_of_query(nodes, step_id, None)
}

/// [`facts_of`] for the named query of a step with several `queries` (its closing facts query), the
/// last one when `query` is `None` and the step has no `sql`.
pub(super) fn facts_of_query(nodes: &[Json], step_id: &str, query: Option<&str>) -> Option<Vec<(String, Vec<String>)>> {
    let step = nodes.iter().find(|node| node.get("id").and_then(Json::as_str) == Some(step_id))?;
    let from_query = || {
        let queries = step.get("queries").and_then(Json::as_array)?;
        let found = query.and_then(|name| queries.iter().find(|q| q.get("name").and_then(Json::as_str) == Some(name)));
        found.or_else(|| queries.last())?.get("sql")?.as_str()
    };
    let sql = step.get("sql").and_then(Json::as_str).or_else(from_query)?;
    let facts = entries(sql);
    if facts.is_empty() {
        return None;
    }
    Some(
        facts
            .into_iter()
            .map(|(key, expression)| {
                let fields = if expression.to_lowercase().contains("list(") {
                    entries(&expression[expression.find('{').unwrap_or(0)..])
                        .into_iter()
                        .map(|(field, _)| field)
                        .collect()
                } else {
                    Vec::new()
                };
                (key, fields)
            })
            .collect(),
    )
}

#[cfg(test)]
mod tests;
