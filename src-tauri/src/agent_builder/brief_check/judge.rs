//! The judge: the cheap model reads the evidence (the masked results of a run, or the agent's steps when there was no
//! run) and says for each item whether it is there.

use serde_json::Value as Json;

use super::checklist::{json_in, Item};
use super::program::Verdict;

/// The user message for the judge: the items, then the evidence.
pub(crate) fn user_message(items: &[&Item], evidence_title: &str, evidence: &str) -> String {
    let list: Vec<String> = items.iter().map(|item| format!("- {}: {}", item.id, item.text)).collect();
    format!("Checklist:\n{}\n\n# {evidence_title}\n{evidence}", list.join("\n"))
}

/// The verdicts in the judge's reply, for the items asked. An item the reply leaves out (or a reply that is not JSON)
/// gets no verdict: it is told as not checked, and never sends the builder to fix it.
pub(crate) fn parse(reply: &str, items: &[&Item]) -> Vec<Verdict> {
    let results: Vec<Json> =
        json_in(reply).and_then(|value| value.get("results").and_then(Json::as_array).cloned()).unwrap_or_default();
    items
        .iter()
        .filter_map(|item| {
            let result =
                results.iter().find(|result| result.get("id").and_then(Json::as_str) == Some(item.id.as_str()))?;
            let pass = result.get("pass").and_then(Json::as_bool)?;
            let reason = result
                .get("reason")
                .and_then(Json::as_str)
                .map(|reason| super::evidence::cut(&super::evidence::mask(reason.trim()), 300))
                .unwrap_or_default();
            Some(Verdict { id: item.id.clone(), pass, reason })
        })
        .collect()
}
