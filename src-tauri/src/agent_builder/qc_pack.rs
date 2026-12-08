//! The checks of a report run for each entity, and the person is told which checks there are.
//!
//! The reference report checks each market on its own (a small control group, an uplift of 100% from
//! a control of zero, an extreme change from last month, a campaign with no outcome, missing data with
//! the file to export) before any text is written. The twelfth retest only checked that the lists were
//! not empty: a country with no rows, or with an extreme change, passed. And the person asked to see
//! which checks are made before the text is written, and the builder answered only in the chat.
//!
//! - [`entity_qc_problem`]: a report whose facts hold a list of entities and whose `rule-check` has no
//!   rule that runs `for_each` entity is sent back (waivable and soft, [`super::waivers`]).
//! - [`checks_line`]: one sentence of the reply that names the checks the agent runs, from the rules of
//!   its `rule-check` steps, so the person sees them without opening the document.
//!
//! What a good rule is (empty entity, extreme change, uplift of a zero control, missing data and the file
//! to export) is in `guides/report_qc.md`, not in code.

use serde_json::Value as Json;

use super::language::Language;
use super::narrative_rules::entity_lists;

/// Most rule names listed in the reply.
const LISTED_RULES: usize = 6;

fn nodes_of(document: &Json) -> Option<&Vec<Json>> {
    document.pointer("/graph/nodes")?.as_array()
}

fn rule_checks(nodes: &[Json]) -> impl Iterator<Item = &Json> {
    nodes.iter().filter(|node| node.get("type").and_then(Json::as_str) == Some("rule-check"))
}

fn rules_of(check: &Json) -> impl Iterator<Item = &Json> {
    check.get("rules").and_then(Json::as_array).into_iter().flatten()
}

/// The problem to send back when the facts hold a list of entities and no rule of the report's checks
/// runs for each of them.
pub(super) fn entity_qc_problem(flow_yaml: &str) -> Option<String> {
    let document: Json = serde_saphyr::from_str(flow_yaml).ok()?;
    let nodes = nodes_of(&document)?;
    rule_checks(nodes).next()?;
    // Only the facts a model step is grounded on are the report's: a list a step the app added holds (the rows
    // of the deck tables) is no entity the person's checks can be asked to run over, and no model can write a
    // rule for it (the fourteenth round sent the model back eight times for it).
    let grounded = grounded_steps(nodes);
    let mut lists: Vec<(String, String)> = Vec::new();
    for node in nodes.iter().filter(|node| node.get("type").and_then(Json::as_str) == Some("duckdb.query")) {
        let step = node.get("id").and_then(Json::as_str).unwrap_or("?");
        if !grounded.iter().any(|id| id == step) {
            continue;
        }
        for key in entity_lists(node) {
            lists.push((step.to_owned(), key));
        }
    }
    if lists.is_empty() {
        return None;
    }
    let per_entity = rule_checks(nodes).flat_map(rules_of).any(|rule| {
        rule.get("for_each")
            .and_then(Json::as_str)
            .is_some_and(|items| lists.iter().any(|(_, key)| items.contains(key)))
    });
    if per_entity {
        return None;
    }
    let listed = lists.iter().map(|(step, key)| format!("`{key}` of step `{step}`")).collect::<Vec<_>>().join(", ");
    Some(format!(
        "The facts hold a list of entities ({listed}) and no rule of the report's `rule-check` runs for each of them, so \
         a country, store or segment with no rows, an extreme change or a missing source passes. Add rules with \
         `for_each: facts.<list>` and `section: \"{{{{ item.<name key> }}}}\"` for what can be wrong with one entity \
         (no rows, a change from the previous month beyond half, a ratio against a control of zero, a campaign with no \
         outcome), as a `warning`, and a message that names the file or column to export when the data is missing"
    ))
}

/// The ids of the steps whose output a model step is grounded on (`grounding.facts`).
fn grounded_steps(nodes: &[Json]) -> Vec<String> {
    nodes
        .iter()
        .filter_map(|node| node.pointer("/grounding/facts")?.as_array())
        .flatten()
        .filter_map(|selector| selector.as_array()?.first()?.as_str().map(str::to_owned))
        .collect()
}

fn humanize(id: &str) -> String {
    id.replace(['_', '-'], " ")
}

/// A sentence that names the checks the agent runs, `None` when it has no `rule-check` rules.
pub(super) fn checks_line(flow_yaml: &str, language: Language) -> Option<String> {
    let document: Json = serde_saphyr::from_str(flow_yaml).ok()?;
    let nodes = nodes_of(&document)?;
    let mut names: Vec<String> = Vec::new();
    for rule in rule_checks(nodes).flat_map(rules_of) {
        let name = rule.get("id").and_then(Json::as_str).map(humanize)?;
        if !names.contains(&name) {
            names.push(name);
        }
    }
    // The checks of text (personal data, forbidden words) are checks the agent runs too: by their titles.
    for node in nodes.iter().filter(|node| node.get("type").and_then(Json::as_str) == Some("text-check")) {
        let id = node.get("id").and_then(Json::as_str).unwrap_or_default();
        let title = node.get("title").and_then(Json::as_str).map_or_else(|| humanize(id), str::to_owned);
        let name = title.trim().trim_end_matches('.').to_owned();
        if !name.is_empty() && !names.contains(&name) {
            names.push(name);
        }
    }
    if names.len() < 2 {
        return None;
    }
    let more = names.len().saturating_sub(LISTED_RULES);
    let shown = names.iter().take(LISTED_RULES).cloned().collect::<Vec<_>>().join(", ");
    Some(match (language, more) {
        (Language::Indonesian, 0) => format!("Cek yang dijalankan sebelum laporan jadi: {shown}."),
        (Language::Indonesian, more) => {
            format!("Cek yang dijalankan sebelum laporan jadi: {shown}, dan {more} lainnya.")
        }
        (_, 0) => format!("Checks it runs before the report is made: {shown}."),
        (_, more) => format!("Checks it runs before the report is made: {shown}, and {more} more."),
    })
}

#[cfg(test)]
mod tests;
