//! The owner's "run without asking" choices for plugin tools, applied to a workflow before it
//! runs or goes online (see [`crate::plugins::tool_approvals`]).
//!
//! Each `agent` step that offers such a tool (`tools: [plugin/tool]`, `plugin/*`, or
//! `{provider, name}`) gets `plugin/tool` in `auto_approve`, so graphrt does not pause before
//! it although it declares `send` or `pay`, and loses the entries of `require_approval` that
//! name exactly that tool (`plugin/tool`), which graphrt would otherwise still ask for. A `*`
//! entry of `require_approval` (ask before every tool) is the step's own choice and stays.
//! The saved agent is never changed: only the copy that runs or goes online.

use serde_json::{Map, Value as Json};

use super::document::EditableDocument;
use crate::error::AppResult;
use crate::plugins::tool_approvals::AutoApproved;

const AGENT_STEP_KIND: &str = "agent";
const TOOLS_KEY: &str = "tools";
const REQUIRE_APPROVAL_KEY: &str = "require_approval";
const AUTO_APPROVE_KEY: &str = "auto_approve";
const ALL_TOOLS: &str = "*";

/// `flow_yaml` with the published choices applied (unchanged when none apply).
///
/// # Errors
/// `Workflow` / `InvalidInput` when a document that needs a change cannot be read or written.
pub fn with_auto_approved(flow_yaml: &str) -> AppResult<String> {
    with_auto_approved_from(flow_yaml, &crate::plugins::tool_approvals::current())
}

/// [`with_auto_approved`] with the choices `choices`.
///
/// # Errors
/// As [`with_auto_approved`].
pub fn with_auto_approved_from(flow_yaml: &str, choices: &AutoApproved) -> AppResult<String> {
    if choices.is_empty() {
        return Ok(flow_yaml.to_owned());
    }
    let base = EditableDocument::parse(flow_yaml)?;
    let mut workflow = base.workflow.clone();
    let mut changed = false;
    for step in workflow.graph.nodes.iter_mut().filter(|node| node.kind == AGENT_STEP_KIND) {
        changed |= apply_to_step(&mut step.config, choices);
    }
    match changed {
        true => base.to_yaml(&workflow),
        false => Ok(flow_yaml.to_owned()),
    }
}

/// Applies `choices` to one agent step's config; true when it changed.
fn apply_to_step(config: &mut Map<String, Json>, choices: &AutoApproved) -> bool {
    let offered = offered_tools(config);
    let allowed: Vec<String> = choices
        .iter()
        .flat_map(|(plugin, tools)| tools.iter().map(move |tool| (plugin, tool)))
        .filter(|(plugin, tool)| {
            offered.iter().any(|(provider, name)| provider == *plugin && (name == *tool || name == ALL_TOOLS))
        })
        .map(|(plugin, tool)| format!("{plugin}/{tool}"))
        .collect();
    if allowed.is_empty() {
        return false;
    }
    let mut changed = false;
    if let Some(entries) = config.get_mut(REQUIRE_APPROVAL_KEY) {
        let before = entries.clone();
        match entries {
            Json::Array(items) => {
                items.retain(|item| item.as_str().is_none_or(|entry| !allowed.iter().any(|tool| tool == entry.trim())));
            }
            Json::String(entry) if allowed.iter().any(|tool| tool == entry.trim()) => {
                *entries = Json::Array(Vec::new())
            }
            _ => {}
        }
        changed |= *entries != before;
        if entries.as_array().is_some_and(Vec::is_empty) {
            config.remove(REQUIRE_APPROVAL_KEY);
        }
    }
    let mut auto_approve: Vec<Json> = match config.get(AUTO_APPROVE_KEY) {
        Some(Json::Array(items)) => items.clone(),
        Some(Json::String(entry)) => vec![Json::from(entry.clone())],
        _ => Vec::new(),
    };
    for tool in allowed {
        if !auto_approve.iter().any(|entry| entry.as_str().map(str::trim) == Some(tool.as_str())) {
            auto_approve.push(Json::from(tool));
            changed = true;
        }
    }
    if changed {
        config.insert(AUTO_APPROVE_KEY.to_owned(), Json::Array(auto_approve));
    }
    changed
}

/// `(provider, name)` of the tools the step lists (`name` may be `*`).
fn offered_tools(config: &Map<String, Json>) -> Vec<(String, String)> {
    let Some(tools) = config.get(TOOLS_KEY).and_then(Json::as_array) else { return Vec::new() };
    tools
        .iter()
        .filter_map(|entry| match entry {
            Json::String(reference) => {
                reference.split_once('/').map(|(provider, name)| (provider.trim().to_owned(), name.trim().to_owned()))
            }
            Json::Object(fields) => {
                let provider = fields.get("provider").and_then(Json::as_str)?;
                let name = fields.get("name").or_else(|| fields.get("tool")).and_then(Json::as_str)?;
                Some((provider.trim().to_owned(), name.trim().to_owned()))
            }
            _ => None,
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeSet;

    use super::*;

    const FLOW: &str = r#"
name: shop
graph:
  nodes:
    - { id: start, type: start }
    - id: helper
      type: agent
      model: { provider: openai, name: gpt-4o-mini }
      query: "Tell the customer"
      tools: ["telegram-bot/send_message", "telegram-bot/get_chat", "stripe/*"]
      require_approval: ["telegram-bot/send_message", "stripe/create_payment_link", "other/send"]
    - id: careful
      type: agent
      model: { provider: openai, name: gpt-4o-mini }
      query: "Ask before everything"
      tools: [{ provider: telegram-bot, name: send_message }]
      require_approval: ["*"]
    - id: unrelated
      type: agent
      model: { provider: openai, name: gpt-4o-mini }
      query: "No plugin tools"
      tools: ["whatsapp-api/send_text"]
      require_approval: ["whatsapp-api/send_text"]
    - { id: end, type: end }
  edges:
    - { source: start, target: helper }
    - { source: helper, target: careful }
    - { source: careful, target: unrelated }
    - { source: unrelated, target: end }
"#;

    fn choices(entries: &[(&str, &[&str])]) -> AutoApproved {
        entries
            .iter()
            .map(|(plugin, tools)| {
                ((*plugin).to_owned(), tools.iter().map(|tool| (*tool).to_owned()).collect::<BTreeSet<_>>())
            })
            .collect()
    }

    fn step_config(flow_yaml: &str, id: &str) -> Map<String, Json> {
        let document = EditableDocument::parse(flow_yaml).unwrap();
        document.workflow.graph.nodes.iter().find(|node| node.id == id).unwrap().config.clone()
    }

    #[test]
    fn allowed_tools_go_to_auto_approve_and_out_of_require_approval() {
        let allowed = choices(&[("telegram-bot", &["send_message"]), ("stripe", &["create_payment_link"])]);
        let flow = with_auto_approved_from(FLOW, &allowed).unwrap();

        let helper = step_config(&flow, "helper");
        assert_eq!(helper["require_approval"], serde_json::json!(["other/send"]));
        assert_eq!(
            helper["auto_approve"],
            serde_json::json!(["stripe/create_payment_link", "telegram-bot/send_message"]),
            "a tool under `stripe/*` is offered too"
        );
        // `*` stays: that step asks before every tool, whatever the plugin page says.
        let careful = step_config(&flow, "careful");
        assert_eq!(careful["require_approval"], serde_json::json!(["*"]));
        assert_eq!(careful["auto_approve"], serde_json::json!(["telegram-bot/send_message"]));
        // A step that offers none of them is left alone.
        let unrelated = step_config(&flow, "unrelated");
        assert_eq!(unrelated["require_approval"], serde_json::json!(["whatsapp-api/send_text"]));
        assert!(!unrelated.contains_key("auto_approve"));
    }

    #[test]
    fn nothing_allowed_leaves_the_document_as_written() {
        assert_eq!(with_auto_approved_from(FLOW, &AutoApproved::new()).unwrap(), FLOW);
        let elsewhere = choices(&[("slack", &["post_message"])]);
        assert_eq!(with_auto_approved_from(FLOW, &elsewhere).unwrap(), FLOW);
    }

    #[test]
    fn an_emptied_require_approval_is_removed_and_applying_twice_changes_nothing() {
        let allowed = choices(&[("whatsapp-api", &["send_text"])]);
        let once = with_auto_approved_from(FLOW, &allowed).unwrap();
        let unrelated = step_config(&once, "unrelated");
        assert!(!unrelated.contains_key("require_approval"), "{unrelated:?}");
        assert_eq!(unrelated["auto_approve"], serde_json::json!(["whatsapp-api/send_text"]));
        assert_eq!(with_auto_approved_from(&once, &allowed).unwrap(), once);
    }
}
