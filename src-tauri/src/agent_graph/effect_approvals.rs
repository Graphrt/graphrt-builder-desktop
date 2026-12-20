//! On this computer, an agent step's tools that declare `effects: write` wait for a person, like the ones that send.
//!
//! graphrt (since graphrt#432) pauses before a tool whose manifest declares `write` when the step lists `write` under
//! `ask_before_effects`. Before a local run, each `agent` step with tools gets `ask_before_effects: [write]` unless it
//! sets the field itself. This covers what [`super::change_approvals`] cannot name: a whole plugin (`crm/*`) whose
//! tools the app did not load, or a tool whose name reads but whose manifest says it writes.
//!
//! Only for a local run: an online agent may run an older graphrt, which refuses a field it does not know
//! (`unknown-field`), so the copy that goes online keeps the `require_approval` entries alone. What the owner lets
//! run on the plugin page and a step every path reaches through "Ask me before continuing" (`auto_approve`) still run
//! without asking: `auto_approve` wins over an effect that waits.
//!
//! The saved agent is never changed: only the copy that runs.

use serde_json::Value as Json;

use super::document::EditableDocument;
use crate::error::AppResult;

const AGENT_STEP_KIND: &str = "agent";
const TOOLS_KEY: &str = "tools";
const ASK_BEFORE_EFFECTS_KEY: &str = "ask_before_effects";
/// The effect that waits on this computer besides `send` and `pay` (which always do).
const WRITE_EFFECT: &str = "write";

/// `flow_yaml` with `ask_before_effects: [write]` on every `agent` step with tools that does not set the field.
///
/// # Errors
/// `Workflow` / `InvalidInput` when a document that needs a change cannot be read or written.
pub fn with_write_effects_asked(flow_yaml: &str) -> AppResult<String> {
    let base = EditableDocument::parse(flow_yaml)?;
    let mut workflow = base.workflow.clone();
    let mut changed = false;
    for step in workflow.graph.nodes.iter_mut().filter(|node| node.kind == AGENT_STEP_KIND) {
        let has_tools = step.config.get(TOOLS_KEY).and_then(Json::as_array).is_some_and(|tools| !tools.is_empty());
        if has_tools && !step.config.contains_key(ASK_BEFORE_EFFECTS_KEY) {
            step.config.insert(ASK_BEFORE_EFFECTS_KEY.to_owned(), Json::Array(vec![Json::from(WRITE_EFFECT)]));
            changed = true;
        }
    }
    match changed {
        true => base.to_yaml(&workflow),
        false => Ok(flow_yaml.to_owned()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn flow(step: &str) -> String {
        format!(
            "version: \"1\"\nname: T\ngraph:\n  nodes:\n    - {{ id: start, type: start }}\n    - id: work\n      type: agent\n      \
             model: {{ provider: openai, name: gpt-4o-mini }}\n      query: Tidy the contacts\n{step}    - {{ id: end, type: end }}\n  \
             edges:\n    - {{ source: start, target: work }}\n    - {{ source: work, target: end }}\n"
        )
    }

    fn effects(yaml: &str) -> Option<Json> {
        let document = EditableDocument::parse(yaml).unwrap();
        document
            .workflow
            .graph
            .nodes
            .iter()
            .find(|node| &*node.id == "work")
            .unwrap()
            .config
            .get(ASK_BEFORE_EFFECTS_KEY)
            .cloned()
    }

    #[test]
    fn a_step_with_tools_asks_before_writing_tools() {
        let yaml = with_write_effects_asked(&flow("      tools: [\"crm/*\"]\n")).unwrap();
        assert_eq!(effects(&yaml), Some(serde_json::json!(["write"])));
    }

    #[test]
    fn a_step_without_tools_or_with_its_own_list_stays() {
        let plain = flow("");
        assert_eq!(with_write_effects_asked(&plain).unwrap(), plain);
        let own = flow("      tools: [\"crm/*\"]\n      ask_before_effects: []\n");
        assert_eq!(with_write_effects_asked(&own).unwrap(), own);
    }
}
