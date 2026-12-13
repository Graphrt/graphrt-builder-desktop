//! Finds tools a draft names that no run would find: an `agents` tool for an agent the
//! user does not have (`agents/csv_reader`), and a `files`, `documents` or `image` tool
//! those providers do not offer (`documents/create_pptx`, `files/read_excel`).
//!
//! graphrt only looks a tool up when the step runs, so such a draft compiles and fails at
//! its first tool call ("agent csv_reader not found", "unknown tool"). The builder sends it
//! back to the model instead. Other providers (plugins, MCP servers) are left alone: a
//! catalog plugin may not be installed yet and an MCP server lists its tools only when
//! connected.

use graphrt_core::graph::GraphNode;
use graphrt_core::Graph;
use serde_json::{Map, Value as Json};

use crate::agent_files::abilities::{DOCUMENTS_PROVIDER, FILES_PROVIDER};
use crate::agent_steps::AGENT_TOOL_PROVIDER;

/// `provider/*`: every tool of the provider.
const ALL_TOOLS: &str = "*";
/// The user's agents the repair message lists at most.
const MAX_LISTED_AGENTS: usize = 20;

/// One of the user's agents a draft may call through the `agents` provider.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct KnownAgent {
    pub id: String,
    pub name: String,
}

/// A tool reference of one step, `provider` and `name` as written.
struct NamedTool<'a> {
    step_id: &'a str,
    provider: &'a str,
    name: &'a str,
}

/// The problem text for the model, or `None` when every agent and built-in tool a
/// step names exists. `agents` are the agents the draft may call.
pub(super) fn unknown_tools_problem(graph: &Graph, agents: &[KnownAgent]) -> Option<String> {
    let mut agent_problems: Vec<String> = Vec::new();
    let mut tool_problems: Vec<String> = Vec::new();
    for tool in graph.nodes().iter().flat_map(named_tools) {
        let provider = tool.provider.trim();
        let name = tool.name.trim();
        if name == ALL_TOOLS {
            continue;
        }
        if provider == AGENT_TOOL_PROVIDER {
            if !agents.iter().any(|agent| agent.id == name) {
                agent_problems.push(format!("step {} calls agent `{name}`, which does not exist", tool.step_id));
            }
            continue;
        }
        let Some(offered) = crate::agent_files::built_in_tool_names(provider) else { continue };
        if !offered.iter().any(|offered_name| offered_name == name) {
            tool_problems.push(format!(
                "step {} uses `{provider}/{name}`, which is not a tool; {provider} has {}{}",
                tool.step_id,
                offered.join(", "),
                provider_hint(provider)
            ));
        }
    }
    if agent_problems.is_empty() && tool_problems.is_empty() {
        return None;
    }
    let mut parts = tool_problems;
    if !agent_problems.is_empty() {
        parts.push(format!("{}. {}", agent_problems.join("; "), agents_hint(agents)));
    }
    Some(parts.join("; "))
}

/// Every tool `node` names: a `tool` step's provider and tool, an `agent` step's `tools`.
fn named_tools(node: &GraphNode) -> Vec<NamedTool<'_>> {
    named_tools_of(&node.id, &node.kind, &node.doc.config)
}

/// [`named_tools`] for a step as written in the document (`kind` and `config`).
fn named_tools_of<'a>(step_id: &'a str, kind: &str, config: &'a Map<String, Json>) -> Vec<NamedTool<'a>> {
    match kind {
        "tool" => tool_step_reference(config)
            .map(|(provider, name)| NamedTool { step_id, provider, name })
            .into_iter()
            .collect(),
        "agent" => config
            .get("tools")
            .and_then(Json::as_array)
            .into_iter()
            .flatten()
            .filter_map(agent_tool_reference)
            .map(|(provider, name)| NamedTool { step_id, provider, name })
            .collect(),
        _ => Vec::new(),
    }
}

/// The tool providers the steps of `workflow` name that are plugins of the catalog and not installed (or that
/// failed to load), sorted. `agent` steps list `tools: [excel-csv/*]` and `tool` steps `provider_id`; neither is a
/// node kind, so the node check never saw them and a saved run failed with `unknown tool provider` (round
/// rerun5, item 378 N14). Built-in providers, `agents` and MCP servers are not plugins and never count.
pub(super) fn missing_plugin_providers(workflow: &graphrt_core::Workflow) -> Vec<String> {
    let catalog = crate::plugins::active::current_catalog();
    let snapshot = crate::plugins::active::current();
    let mut missing: Vec<String> = workflow
        .graph
        .nodes
        .iter()
        .flat_map(|node| named_tools_of(&node.id, &node.kind, &node.config))
        .map(|tool| tool.provider.trim())
        .filter(|provider| graphrt_plugin::is_valid_name(provider))
        .filter(|provider| !is_built_in_provider(provider))
        .filter(|provider| catalog.as_ref().is_some_and(|catalog| catalog.plugins.iter().any(|p| p.name == *provider)))
        .filter(|provider| {
            !snapshot.as_ref().is_some_and(|snapshot| {
                snapshot.plugins.iter().any(|plugin| plugin.name == *provider && plugin.load_error.is_none())
            })
        })
        .map(str::to_owned)
        .collect();
    missing.sort();
    missing.dedup();
    missing
}

fn is_built_in_provider(provider: &str) -> bool {
    provider == AGENT_TOOL_PROVIDER || crate::agent_files::built_in_tool_names(provider).is_some()
}

/// `(provider, tool_name)` of a `tool` step (graphrt reads `provider_id`, `provider` or `provider_name`).
fn tool_step_reference(config: &Map<String, Json>) -> Option<(&str, &str)> {
    let provider = ["provider_id", "provider", "provider_name"]
        .iter()
        .find_map(|field| config.get(*field).and_then(Json::as_str))?;
    let name = config.get("tool_name").and_then(Json::as_str)?;
    Some((provider, name))
}

/// `(provider, name)` of an `agent` step's tool: `"provider/name"` or `{provider, name}`.
fn agent_tool_reference(tool: &Json) -> Option<(&str, &str)> {
    match tool {
        Json::String(path) => path.split_once('/'),
        Json::Object(pair) => {
            Some((pair.get("provider").and_then(Json::as_str)?, pair.get("name").and_then(Json::as_str)?))
        }
        _ => None,
    }
}

/// What a model that invented a file tool usually wanted instead.
fn provider_hint(provider: &str) -> &'static str {
    match provider {
        FILES_PROVIDER => " (`read` reads text, CSV, PDF, Word, Excel and PowerPoint files)",
        DOCUMENTS_PROVIDER => " (PDF, Word and Excel only)",
        _ => "",
    }
}

/// Which agents exist, and how to do the work without one.
fn agents_hint(agents: &[KnownAgent]) -> String {
    let instead = "To read or write files use an `agent` step with `tools: [files/*]` (plus `documents/*` to make \
                   a PDF, Word or Excel file); anything else goes in this agent's own steps";
    if agents.is_empty() {
        return format!("The user has no agents to call. {instead}");
    }
    let listed: Vec<String> =
        agents.iter().take(MAX_LISTED_AGENTS).map(|agent| format!("`{}` ({})", agent.id, agent.name)).collect();
    let more = agents.len().saturating_sub(MAX_LISTED_AGENTS);
    let more = if more > 0 { format!(" and {more} more") } else { String::new() };
    format!("Call agents by id; the user's agents are: {}{more}. {instead}", listed.join(", "))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn graph(steps: &str) -> Graph {
        let yaml = format!(
            "version: \"1\"\nname: Tools\ngraph:\n  nodes:\n    - id: start\n      type: start\n      variables: []\n{steps}    - id: end\n      type: end\n      outputs: []\n  edges:\n    - {{ source: start, target: work }}\n    - {{ source: work, target: end }}\n"
        );
        crate::flow::compile_draft(&yaml).unwrap()
    }

    fn agent_step(tools: &str) -> Graph {
        graph(&format!(
            "    - id: work\n      type: agent\n      model: {{ provider: openai, name: gpt-4o-mini }}\n      instruction: Do the job\n      query: go\n      tools: {tools}\n"
        ))
    }

    fn tool_step(provider: &str, tool_name: &str) -> Graph {
        graph(&format!(
            "    - id: work\n      type: tool\n      provider_id: {provider}\n      tool_name: \"{tool_name}\"\n      tool_parameters: {{}}\n"
        ))
    }

    fn lead_qualifier() -> Vec<KnownAgent> {
        vec![KnownAgent { id: "agent-123".into(), name: "Lead qualifier".into() }]
    }

    #[test]
    fn built_in_tool_names_come_from_the_real_tools() {
        let documents = crate::agent_files::built_in_tool_names("documents").unwrap();
        assert_eq!(documents, ["create_pdf", "create_docx", "create_xlsx"]);
        let files = crate::agent_files::built_in_tool_names("files").unwrap();
        assert!(files.contains(&"read".to_owned()) && !files.contains(&"delete".to_owned()), "{files:?}");
        assert!(crate::agent_files::built_in_tool_names("image").unwrap().contains(&"view".to_owned()));
        assert_eq!(crate::agent_files::built_in_tool_names("agents"), None);
    }

    #[test]
    fn a_tool_step_calling_an_agent_that_does_not_exist_is_a_problem() {
        for invented in ["your_powerpoint_generation_agent", "csv_reader", "files.read", "files.read_csv"] {
            let problem = unknown_tools_problem(&tool_step("agents", invented), &lead_qualifier()).expect(invented);
            assert!(problem.contains(&format!("calls agent `{invented}`, which does not exist")), "{problem}");
            assert!(problem.contains("`agent-123` (Lead qualifier)"), "{problem}");
        }
        let problem = unknown_tools_problem(&tool_step("agents", "csv_reader"), &[]).unwrap();
        assert!(problem.contains("The user has no agents to call"), "{problem}");
        assert!(problem.contains("`tools: [files/*]`"), "{problem}");
    }

    #[test]
    fn a_tool_step_with_a_file_tool_that_does_not_exist_is_a_problem() {
        for invented in ["read_excel", "read_csv", "update_presentation"] {
            let problem = unknown_tools_problem(&tool_step("files", invented), &[]).expect(invented);
            assert!(problem.contains(&format!("uses `files/{invented}`, which is not a tool")), "{problem}");
            assert!(problem.contains("files has list, read, search, write, info"), "{problem}");
        }
    }

    #[test]
    fn agent_step_tools_that_do_not_exist_are_problems() {
        let problem =
            unknown_tools_problem(&agent_step("[files/*, documents/create_pptx, documents/create_pdf]"), &[]).unwrap();
        assert!(
            problem.contains(
                "step work uses `documents/create_pptx`, which is not a tool; documents has create_pdf, create_docx, create_xlsx"
            ),
            "{problem}"
        );
        assert!(!problem.contains("create_pdf`"), "a real tool is no problem: {problem}");

        let problem = unknown_tools_problem(&agent_step("[agents/files.read_csv]"), &lead_qualifier()).unwrap();
        assert!(problem.contains("calls agent `files.read_csv`, which does not exist"), "{problem}");

        let problem = unknown_tools_problem(&agent_step("[{ provider: image, name: generate }]"), &[]).unwrap();
        assert!(problem.contains("`image/generate`, which is not a tool"), "{problem}");
    }

    #[test]
    fn real_agents_wildcards_built_in_tools_and_plugins_pass() {
        let agents = lead_qualifier();
        let accepted = [
            agent_step("[files/*, documents/*, image/*]"),
            agent_step("[files/read, files/write, documents/create_docx, documents/create_xlsx, image/view]"),
            agent_step("[agents/agent-123, agents/*]"),
            agent_step("[{ provider: agents, name: agent-123 }]"),
            tool_step("agents", "agent-123"),
            tool_step("files", "read"),
            tool_step("documents", "create_pdf"),
            // Plugins and MCP servers may not be installed or connected while drafting.
            tool_step("google_sheets", "append_row"),
            tool_step("\"mcp:github\"", "create_issue"),
            agent_step("[google_sheets/append_row, \"mcp:maps/*\"]"),
        ];
        for graph in &accepted {
            assert_eq!(unknown_tools_problem(graph, &agents), None);
        }
    }

    #[test]
    fn the_listed_agents_are_capped() {
        let agents: Vec<KnownAgent> =
            (0..25).map(|index| KnownAgent { id: format!("a{index}"), name: format!("Agent {index}") }).collect();
        let problem = unknown_tools_problem(&tool_step("agents", "nope"), &agents).unwrap();
        assert!(problem.contains("`a19` (Agent 19) and 5 more"), "{problem}");
        assert!(!problem.contains("`a20`"), "{problem}");
    }
}
