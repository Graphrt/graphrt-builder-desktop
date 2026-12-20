//! Plugin tools that change something without sending ask before each call, like the ones that send.
//!
//! graphrt pauses an `agent` step before a tool whose manifest declares `send` or `pay`. A tool that
//! only writes (`update_order`, `delete_row`, a manifest's `effects: write`) runs without a person
//! unless the step lists it under `require_approval`. The builder already writes those entries; a
//! workflow written by hand or imported from a project may not. So before a run, and before an agent
//! goes online, each `agent` step gets `plugin/tool` in `require_approval` for every such tool it
//! offers (`plugin/tool` or `plugin/*`), unless:
//! - the owner lets the tool run without asking (the plugin page; [`crate::plugins::tool_approvals`]);
//! - the step already asks about it (`*`, `plugin/tool` or its name) or lets it run (`auto_approve`);
//! - every path reaches the step through an "Ask me before continuing" step: the person approved there
//!   (one question per decision, see [`super::auto_approve::asked_once`]).
//!
//! MCP servers' tools ask the same way: graphrt knows nothing of an MCP server's approval policy, so
//! each tool the server's policy counts as sending or changing (`crate::mcp::tool_sends_in`: not one of
//! its read-only patterns, and not relaxed by the user) gets `server/tool` in `require_approval`. A
//! `server/*` entry stands for the tools the server listed at its last connection test; without such
//! a list it is left to the builder's approval check (it counts as a tool that sends).
//!
//! The saved agent is never changed: only the copy that runs or goes online.

use serde_json::{Map, Value as Json};

use super::auto_approve::entries_of;
use super::document::EditableDocument;
use crate::error::AppResult;
use crate::flow::agent_profile::tool_references;
use crate::mcp::McpServerDefinition;
use crate::plugins::tool_approvals::ChangingTools;

const AGENT_STEP_KIND: &str = "agent";
const REQUIRE_APPROVAL_KEY: &str = "require_approval";
const AUTO_APPROVE_KEY: &str = "auto_approve";
const ALL_TOOLS: &str = "*";

/// `flow_yaml` with the loaded plugins' changing tools asked about (see the module docs).
///
/// # Errors
/// `Workflow` / `InvalidInput` when a document that needs a change cannot be read or written.
pub fn with_change_approvals(flow_yaml: &str) -> AppResult<String> {
    with_change_approvals_from(flow_yaml, &crate::plugins::tool_approvals::changing_tools(), &crate::mcp::current())
}

/// [`with_change_approvals`] with the plugins' changing tools `changing` and the MCP servers
/// `mcp_servers`. Unchanged when no step offers one it does not ask about, or when the document does
/// not compile (the run reports that itself).
///
/// # Errors
/// As [`with_change_approvals`].
pub fn with_change_approvals_from(
    flow_yaml: &str,
    changing: &ChangingTools,
    mcp_servers: &[McpServerDefinition],
) -> AppResult<String> {
    if changing.is_empty() && mcp_servers.is_empty() {
        return Ok(flow_yaml.to_owned());
    }
    let Ok(graph) = crate::flow::compile_flow(flow_yaml) else { return Ok(flow_yaml.to_owned()) };
    let approved = crate::flow::agent_steps_behind_approval(&graph);
    let base = EditableDocument::parse(flow_yaml)?;
    let mut workflow = base.workflow.clone();
    let mut changed = false;
    for step in workflow
        .graph
        .nodes
        .iter_mut()
        .filter(|node| node.kind == AGENT_STEP_KIND && !approved.iter().any(|id| *id == *node.id))
    {
        changed |= ask_in_step(&mut step.config, changing, mcp_servers);
    }
    match changed {
        true => base.to_yaml(&workflow),
        false => Ok(flow_yaml.to_owned()),
    }
}

/// Adds the step's unasked changing tools to its `require_approval`; true when it changed.
fn ask_in_step(config: &mut Map<String, Json>, changing: &ChangingTools, mcp_servers: &[McpServerDefinition]) -> bool {
    let asked = entries_of(config, REQUIRE_APPROVAL_KEY);
    if asked.iter().any(|entry| entry == ALL_TOOLS) {
        return false;
    }
    let allowed = entries_of(config, AUTO_APPROVE_KEY);
    let mut added: Vec<String> = Vec::new();
    for (provider, name) in tool_references(config) {
        for tool in tools_that_ask(&provider, &name, changing, mcp_servers) {
            let reference = format!("{provider}/{tool}");
            let covered = names(&asked, &provider, &tool) || names(&allowed, &provider, &tool);
            if !covered && !added.contains(&reference) {
                added.push(reference);
            }
        }
    }
    if added.is_empty() {
        return false;
    }
    let mut entries: Vec<Json> = asked.into_iter().map(Json::from).collect();
    entries.extend(added.into_iter().map(Json::from));
    config.insert(REQUIRE_APPROVAL_KEY.to_owned(), Json::Array(entries));
    true
}

/// The tools of `provider` that the entry `name` (a tool or `*`) offers and that must ask: a plugin's changing
/// tools, or an MCP server's tools its policy counts as sending or changing.
fn tools_that_ask(
    provider: &str,
    name: &str,
    changing: &ChangingTools,
    mcp_servers: &[McpServerDefinition],
) -> Vec<String> {
    if let Some(tools) = changing.get(provider) {
        return tools.iter().filter(|tool| name == ALL_TOOLS || *tool == name).cloned().collect();
    }
    let server_name = provider.strip_prefix(crate::mcp::PROVIDER_PREFIX).unwrap_or(provider);
    let Some(server) = mcp_servers.iter().find(|server| server.name == server_name) else { return Vec::new() };
    let offered: Vec<String> = if name == ALL_TOOLS {
        server.known_tools.iter().map(|tool| tool.name.clone()).collect()
    } else {
        vec![name.to_owned()]
    };
    offered.into_iter().filter(|tool| crate::mcp::tool_sends_in(mcp_servers, provider, tool) == Some(true)).collect()
}

/// Whether `entries` name `provider/tool` the way graphrt's agent node reads them: `*`, `provider/tool`,
/// the tool's name or the name offered to the model (`provider/*` is not one of them).
fn names(entries: &[String], provider: &str, tool: &str) -> bool {
    let offered: String = tool
        .chars()
        .map(|character| if character.is_ascii_alphanumeric() || character == '-' { character } else { '_' })
        .collect();
    entries
        .iter()
        .any(|entry| entry == ALL_TOOLS || *entry == format!("{provider}/{tool}") || entry == tool || *entry == offered)
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeSet;

    use super::*;

    fn changing() -> ChangingTools {
        ChangingTools::from([
            ("crm".to_owned(), BTreeSet::from(["update_contact".to_owned(), "delete_contact".to_owned()])),
            ("sheets".to_owned(), BTreeSet::from(["append_row".to_owned()])),
        ])
    }

    fn flow(step: &str, before: &str) -> String {
        format!(
            r#"version: "1"
name: T
graph:
  nodes:
    - {{ id: start, type: start }}
{before}    - id: work
      type: agent
      model: {{ provider: openai, name: gpt-4o-mini }}
      query: Tidy the contacts
{step}    - {{ id: end, type: end }}
  edges:
{edges}    - {{ source: work, target: end }}
"#,
            edges = if before.is_empty() {
                "    - { source: start, target: work }\n".to_owned()
            } else {
                "    - { source: start, target: ask }\n    - { source: ask, target: work, handle: approve }\n"
                    .to_owned()
            }
        )
    }

    fn asked(yaml: &str) -> Vec<String> {
        let document = EditableDocument::parse(yaml).unwrap();
        let step = document.workflow.graph.nodes.iter().find(|node| &*node.id == "work").unwrap();
        entries_of(&step.config, REQUIRE_APPROVAL_KEY)
    }

    #[test]
    fn a_changing_tool_the_step_offers_asks_before_each_call() {
        let yaml = flow("      tools: [crm/update_contact, crm/search_contacts]\n", "");
        assert_eq!(asked(&with_change_approvals_from(&yaml, &changing(), &[]).unwrap()), ["crm/update_contact"]);
    }

    #[test]
    fn a_whole_plugin_stands_for_each_of_its_changing_tools() {
        let yaml = flow("      tools: [\"crm/*\", { provider: sheets, name: append_row }]\n      require_approval: [delete_contact]\n", "");
        assert_eq!(
            asked(&with_change_approvals_from(&yaml, &changing(), &[]).unwrap()),
            ["delete_contact", "crm/update_contact", "sheets/append_row"]
        );
    }

    #[test]
    fn what_the_step_already_decides_stays() {
        for step in [
            "      tools: [crm/update_contact]\n      require_approval: [\"*\"]\n",
            "      tools: [crm/update_contact]\n      require_approval: crm/update_contact\n",
            "      tools: [crm/update_contact]\n      auto_approve: [update_contact]\n",
            "      tools: [crm/search_contacts, files/*]\n",
        ] {
            let yaml = flow(step, "");
            assert_eq!(with_change_approvals_from(&yaml, &changing(), &[]).unwrap(), yaml, "{step}");
        }
    }

    #[test]
    fn a_step_the_person_approved_before_is_not_asked_again() {
        let ask = "    - id: ask\n      type: human-input\n      prompt: Go?\n      \
                   actions: [{ id: approve, title: Approve }]\n";
        let yaml = flow("      tools: [crm/update_contact]\n", ask);
        assert_eq!(with_change_approvals_from(&yaml, &changing(), &[]).unwrap(), yaml);
    }

    #[test]
    fn nothing_changes_without_changing_tools_or_a_document_that_compiles() {
        let yaml = flow("      tools: [crm/update_contact]\n", "");
        assert_eq!(with_change_approvals_from(&yaml, &ChangingTools::new(), &[]).unwrap(), yaml);
        assert_eq!(with_change_approvals_from("name: [broken", &changing(), &[]).unwrap(), "name: [broken");
    }

    fn upwork(known_tools: &[&str]) -> McpServerDefinition {
        let server = crate::plugins::host::PluginMcpServer {
            spec: serde_json::from_value(serde_json::json!({
                "url": "https://mcp.upwork.com/mcp", "auth": "oauth",
                "approval": {"default": "ask", "read_only": ["find_*", "get_*", "list_*"]}
            }))
            .unwrap(),
            guide: None,
        };
        let mut definition = crate::mcp::plugin_servers::definition_for("upwork", &server).unwrap();
        definition.known_tools = known_tools
            .iter()
            .map(|name| crate::mcp::McpToolInfo {
                name: (*name).into(),
                description: String::new(),
                input_schema: None,
            })
            .collect();
        definition
    }

    #[test]
    fn an_mcp_server_s_tools_that_are_not_read_only_ask_before_each_call() {
        let servers = [upwork(&["find_jobs", "list_accounts", "send_proposal", "withdraw_proposal"])];
        let wildcard = flow("      tools: [\"upwork/*\"]\n", "");
        assert_eq!(
            asked(&with_change_approvals_from(&wildcard, &ChangingTools::new(), &servers).unwrap()),
            ["upwork/send_proposal", "upwork/withdraw_proposal"]
        );
        let named = flow("      tools: [mcp:upwork/send_proposal, mcp:upwork/find_jobs]\n", "");
        assert_eq!(
            asked(&with_change_approvals_from(&named, &ChangingTools::new(), &servers).unwrap()),
            ["mcp:upwork/send_proposal"]
        );
        // Without the list of its tools a whole server is left to the builder's approval check.
        let unknown = flow("      tools: [\"upwork/*\"]\n", "");
        assert_eq!(with_change_approvals_from(&unknown, &ChangingTools::new(), &[upwork(&[])]).unwrap(), unknown);
    }
}
