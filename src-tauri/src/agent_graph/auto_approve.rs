//! The owner's "run without asking" choices for plugin tools, applied to a workflow before it
//! runs or goes online (see [`crate::plugins::tool_approvals`]).
//!
//! Each `agent` step that offers such a tool (`tools: [plugin/tool]`, `plugin/*`, or
//! `{provider, name}`) gets `plugin/tool` in `auto_approve`, so graphrt does not pause before
//! it although it declares `send` or `pay`, and loses the entries of `require_approval` that
//! name exactly that tool (`plugin/tool`), which graphrt would otherwise still ask for. A `*`
//! entry of `require_approval` (ask before every tool) is the step's own choice and stays.
//!
//! One question per decision: an `agent` step that every path reaches through an "Ask me
//! before continuing" step (`human-input`) was approved there, so it gets `*` in
//! `auto_approve` too and graphrt does not stop again before each tool that sends or pays
//! ([`asked_once`]). Its own `require_approval` still asks: that is the step's choice.
//!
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
/// "Ask me before continuing".
const HUMAN_INPUT_KIND: &str = "human-input";

/// `flow_yaml` with the published choices applied (unchanged when none apply), after the changing plugin tools ask
/// first ([`super::change_approvals`]).
///
/// # Errors
/// `Workflow` / `InvalidInput` when a document that needs a change cannot be read or written.
pub fn with_auto_approved(flow_yaml: &str) -> AppResult<String> {
    // First the plugin tools that change something without sending are asked about (unless the owner lets them run).
    let flow_yaml = super::change_approvals::with_change_approvals(flow_yaml)?;
    asked_once(&with_auto_approved_from(&flow_yaml, &crate::plugins::tool_approvals::current())?)
}

/// `flow_yaml` with `*` in the `auto_approve` of every `agent` step with tools that only an
/// approval step leads to (see the module docs). Unchanged when there is none, or when the
/// document does not compile (the run reports that itself).
///
/// # Errors
/// `Workflow` when a document that needs a change cannot be written.
pub fn asked_once(flow_yaml: &str) -> AppResult<String> {
    let Ok(graph) = crate::flow::compile_flow(flow_yaml) else { return Ok(flow_yaml.to_owned()) };
    let approved = crate::flow::agent_steps_behind_approval(&graph);
    if approved.is_empty() {
        return Ok(flow_yaml.to_owned());
    }
    let base = EditableDocument::parse(flow_yaml)?;
    let mut workflow = base.workflow.clone();
    let mut changed = false;
    for step in workflow.graph.nodes.iter_mut().filter(|node| approved.iter().any(|id| *id == *node.id)) {
        let has_tools = step.config.get(TOOLS_KEY).and_then(Json::as_array).is_some_and(|tools| !tools.is_empty());
        if !has_tools {
            continue;
        }
        let mut auto_approve: Vec<Json> = match step.config.get(AUTO_APPROVE_KEY) {
            Some(Json::Array(items)) => items.clone(),
            Some(Json::String(entry)) => vec![Json::from(entry.clone())],
            _ => Vec::new(),
        };
        if auto_approve.iter().any(|entry| entry.as_str().map(str::trim) == Some(ALL_TOOLS)) {
            continue;
        }
        auto_approve.push(Json::from(ALL_TOOLS));
        step.config.insert(AUTO_APPROVE_KEY.to_owned(), Json::Array(auto_approve));
        changed = true;
    }
    match changed {
        true => base.to_yaml(&workflow),
        false => Ok(flow_yaml.to_owned()),
    }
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

/// Tool names, by plugin name, whose manifest declares `send` or `pay`.
pub type SendingTools = std::collections::BTreeMap<String, std::collections::BTreeSet<String>>;

/// The tools of `flow_yaml`'s `agent` steps that graphrt 0.7 asks about before each call and
/// 0.6 ran without asking: the ones that declare `send` or `pay` (`sending`) and that the step
/// neither lets run (`auto_approve`) nor already asks about (`require_approval`). `plugin/tool`,
/// each once, in the order the steps offer them. `plugin/*` stands for each such tool of the
/// plugin.
///
/// # Errors
/// `Workflow` / `InvalidInput` when the document cannot be read.
pub fn tools_that_start_asking(flow_yaml: &str, sending: &SendingTools) -> AppResult<Vec<String>> {
    let document = EditableDocument::parse(flow_yaml)?;
    let mut found: Vec<String> = Vec::new();
    for step in document.workflow.graph.nodes.iter().filter(|node| node.kind == AGENT_STEP_KIND) {
        let allowed = entries_of(&step.config, AUTO_APPROVE_KEY);
        let asked = entries_of(&step.config, REQUIRE_APPROVAL_KEY);
        for (provider, name) in offered_tools(&step.config) {
            let Some(declared) = sending.get(&provider) else { continue };
            let names: Vec<&String> = if name == ALL_TOOLS {
                declared.iter().collect()
            } else {
                declared.iter().filter(|tool| **tool == name).collect()
            };
            for tool in names {
                let covered = |entries: &[String]| covers(entries, &provider, tool);
                let reference = format!("{provider}/{tool}");
                if !covered(&allowed) && !covered(&asked) && !found.contains(&reference) {
                    found.push(reference);
                }
            }
        }
    }
    Ok(found)
}

/// Whether a run of `flow_yaml` can stop and wait for a person: an "Ask me before continuing"
/// step (`human-input`), or an `agent` step that asks before some tool (`require_approval`). A
/// document that cannot be read counts as one that can.
pub fn can_stop_for_a_person(flow_yaml: &str) -> bool {
    let Ok(document) = EditableDocument::parse(flow_yaml) else { return true };
    document.workflow.graph.nodes.iter().any(|node| {
        node.kind == HUMAN_INPUT_KIND
            || (node.kind == AGENT_STEP_KIND && !entries_of(&node.config, REQUIRE_APPROVAL_KEY).is_empty())
    })
}

/// The entries of a list field (`auto_approve`, `require_approval`); a single string is one.
pub(super) fn entries_of(config: &Map<String, Json>, key: &str) -> Vec<String> {
    match config.get(key) {
        Some(Json::Array(items)) => {
            items.iter().filter_map(Json::as_str).map(|entry| entry.trim().to_owned()).collect()
        }
        Some(Json::String(entry)) => vec![entry.trim().to_owned()],
        _ => Vec::new(),
    }
}

/// Whether `entries` name `provider/tool`: `*`, `provider/*`, `provider/tool` or the tool name.
fn covers(entries: &[String], provider: &str, tool: &str) -> bool {
    entries.iter().any(|entry| {
        entry == ALL_TOOLS
            || *entry == format!("{provider}/{ALL_TOOLS}")
            || *entry == format!("{provider}/{tool}")
            || entry == tool
    })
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

    /// An "Ask me before continuing" step, then an agent step whose tool sends.
    const APPROVE_THEN_SEND: &str = r#"
version: "1"
name: approve-then-send
graph:
  nodes:
    - { id: start, type: start }
    - id: approve
      type: human-input
      prompt: "Tell the customer the order is ready?"
      actions:
        - { id: approve, title: Approve }
        - { id: reject, title: Reject }
    - id: tell
      type: agent
      model: { provider: openai, name: gpt-4o-mini }
      query: "Tell the customer"
      tools: ["shop/notify"]
    - { id: end, type: end, outputs: [{ variable: text, value_selector: [tell, text] }] }
  edges:
    - { source: start, target: approve }
    - { source: approve, target: tell, handle: approve }
    - { source: tell, target: end }
"#;

    #[test]
    fn an_agent_step_only_an_approval_leads_to_is_approved_there() {
        let once = asked_once(APPROVE_THEN_SEND).unwrap();
        assert_eq!(step_config(&once, "tell")["auto_approve"], serde_json::json!(["*"]));
        assert_eq!(asked_once(&once).unwrap(), once, "applying twice changes nothing");

        // Reachable without the approval (a second path from the start): graphrt keeps asking.
        let around = APPROVE_THEN_SEND.replace(
            "    - { source: tell, target: end }",
            "    - { source: tell, target: end }\n    - { source: start, target: tell }",
        );
        assert_eq!(asked_once(&around).unwrap(), around);
        // Its own require_approval is the step's choice: it stays and graphrt asks for it.
        let own = APPROVE_THEN_SEND.replace(
            "      tools: [\"shop/notify\"]",
            "      tools: [\"shop/notify\"]\n      require_approval: [\"shop/notify\"]",
        );
        let own_once = step_config(&asked_once(&own).unwrap(), "tell");
        assert_eq!(own_once["require_approval"], serde_json::json!(["shop/notify"]));
        // An agent step without tools has nothing to approve.
        let toolless = APPROVE_THEN_SEND.replace("      tools: [\"shop/notify\"]\n", "");
        assert_eq!(asked_once(&toolless).unwrap(), toolless);
    }

    /// A tool that sends (`effects: [send]`), counting its calls.
    #[derive(Debug, Default)]
    struct SendingTools {
        calls: std::sync::Mutex<Vec<String>>,
    }

    impl graphrt_core::tool::ToolRuntime for SendingTools {
        fn list(
            &self,
        ) -> futures::future::BoxFuture<'_, Result<Vec<graphrt_core::tool::ToolSpec>, graphrt_core::tool::ToolError>>
        {
            let spec = graphrt_core::tool::ToolSpec::new(
                "notify",
                "Message the customer",
                serde_json::json!({"type": "object"}),
            )
            .with_effects(vec![graphrt_core::tool::ToolEffect::Send]);
            Box::pin(async move { Ok(vec![spec]) })
        }

        fn call<'a>(
            &'a self,
            name: &'a str,
            _arguments: Json,
            _context: &'a graphrt_core::tool::ToolCallContext,
        ) -> futures::future::BoxFuture<'a, Result<graphrt_core::tool::ToolOutput, graphrt_core::tool::ToolError>>
        {
            self.calls.lock().unwrap().push(name.to_owned());
            Box::pin(async move { Ok(graphrt_core::tool::ToolOutput::text("sent")) })
        }
    }

    /// Runs `flow_yaml`, answers every pause with Approve (or allows every tool call), and
    /// returns the kinds of the pauses in order and the tool calls made.
    async fn pauses_until_done(flow_yaml: &str) -> (Vec<String>, Vec<String>) {
        use futures::StreamExt;
        use graphrt_core::event::Event;
        use graphrt_core::value::Value;
        use graphrt_core::{Engine, RunInput, Services};
        use graphrt_llm::mock::MockModel;

        let tools = std::sync::Arc::new(SendingTools::default());
        let model = std::sync::Arc::new(MockModel::new(vec![
            MockModel::tool_calls(&[("c1", "notify", "{\"text\": \"Your order is ready\"}")]),
            MockModel::text("Told the customer"),
        ]));
        let mut registry = graphrt_core::tool::ToolRegistry::new();
        registry.add("shop", tools.clone() as std::sync::Arc<dyn graphrt_core::tool::ToolRuntime>);
        let services = Services::new()
            .with(graphrt_llm::ModelRegistry::new().with("openai", model as std::sync::Arc<dyn graphrt_llm::ChatModel>))
            .with(registry);
        let graph = crate::flow::compile_flow(flow_yaml).unwrap();
        let engine = Engine::new(std::sync::Arc::new(graph)).with_services(services);

        let mut pauses = Vec::new();
        let mut input = RunInput::new();
        loop {
            let mut stream = engine.run(input);
            let mut paused = None;
            while let Some(event) = stream.next().await {
                match event {
                    Event::RunPaused { reasons, snapshot } => paused = Some((reasons, snapshot)),
                    Event::RunFailed { error, .. } => panic!("the run failed: {error}"),
                    _ => {}
                }
            }
            let Some((reasons, snapshot)) = paused else { break };
            let mut answers = indexmap::IndexMap::new();
            for reason in &reasons {
                pauses.push(reason.kind.to_string());
                let answer = match &*reason.kind {
                    "tool_approval" => serde_json::json!({"approvals": {"c1": true}}),
                    _ => serde_json::json!({"action": "approve", "values": {}}),
                };
                answers.insert(reason.node_id.clone().unwrap_or_default(), Value::from_json(answer));
            }
            assert!(pauses.len() < 5, "the run keeps pausing: {pauses:?}");
            input = RunInput::new().resume(*snapshot, answers);
        }
        let calls = tools.calls.lock().unwrap().clone();
        (pauses, calls)
    }

    #[tokio::test]
    async fn the_person_is_asked_once_before_an_agent_step_behind_an_approval_sends() {
        // As written, graphrt asks again before the tool that sends (graphrt#205).
        let (pauses, calls) = pauses_until_done(APPROVE_THEN_SEND).await;
        assert_eq!(pauses, ["human_input", "tool_approval"]);
        assert_eq!(calls, ["notify"]);

        let (pauses, calls) = pauses_until_done(&asked_once(APPROVE_THEN_SEND).unwrap()).await;
        assert_eq!(pauses, ["human_input"], "one decision, one question");
        assert_eq!(calls, ["notify"]);
    }

    fn sending_tools() -> super::SendingTools {
        super::SendingTools::from([
            ("telegram-bot".to_owned(), BTreeSet::from(["send_message".to_owned()])),
            ("stripe".to_owned(), BTreeSet::from(["create_payment_link".to_owned(), "refund".to_owned()])),
        ])
    }

    #[test]
    fn tools_that_send_or_pay_without_auto_approve_start_asking() {
        // helper: send_message is asked already, stripe/* offers two paying tools, one asked.
        // careful: asks before everything. unrelated: no plugin tools.
        let asking = tools_that_start_asking(FLOW, &sending_tools()).unwrap();
        assert_eq!(asking, ["stripe/refund"]);
    }

    #[test]
    fn runs_that_can_stop_for_a_person() {
        assert!(can_stop_for_a_person(FLOW), "an agent step asks before some tools");
        let ask = "name: x\ngraph:\n  nodes:\n    - { id: start, type: start }\n    - { id: ok, type: human-input }\n    - { id: end, type: end }\n  edges:\n    - { source: start, target: ok }\n    - { source: ok, target: end }\n";
        assert!(can_stop_for_a_person(ask));
        let plain = ask.replace("type: human-input", "type: llm");
        assert!(!can_stop_for_a_person(&plain));
    }

    #[test]
    fn auto_approve_and_unknown_effects_do_not_start_asking() {
        let flow = r#"
name: shop
graph:
  nodes:
    - { id: start, type: start }
    - id: seller
      type: agent
      model: { provider: openai, name: gpt-4o-mini }
      query: "Sell"
      tools: ["telegram-bot/send_message", "stripe/create_payment_link", "stripe/refund", "crm/get_contact"]
      auto_approve: ["telegram-bot/*", "refund"]
    - id: again
      type: agent
      model: { provider: openai, name: gpt-4o-mini }
      query: "Sell again"
      tools: [{ provider: stripe, name: create_payment_link }]
    - { id: end, type: end }
  edges:
    - { source: start, target: seller }
    - { source: seller, target: again }
    - { source: again, target: end }
"#;
        let asking = tools_that_start_asking(flow, &sending_tools()).unwrap();
        assert_eq!(asking, ["stripe/create_payment_link"], "each tool once, the CRM tool declares nothing");
        let everything = flow.replace(r#"auto_approve: ["telegram-bot/*", "refund"]"#, r#"auto_approve: "*""#);
        assert_eq!(tools_that_start_asking(&everything, &sending_tools()).unwrap(), ["stripe/create_payment_link"]);
        assert!(
            tools_that_start_asking(flow, &super::SendingTools::new()).unwrap().is_empty(),
            "no plugin declares send"
        );
    }
}
