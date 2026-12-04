//! "Start from scratch" on the New agent screen: an agent with only a start and an end step,
//! made without any model. The person adds the steps in the builder's Nodes view.

use crate::error::AppResult;
use crate::storage::models::{Agent, AgentKind, NewAgent};
use crate::storage::Database;

/// Name given when the person does not pick one (they can rename the agent in the builder).
pub const DEFAULT_NAME: &str = "New agent";

/// The workflow of a blank agent: `start -> end`, no inputs and no outputs.
///
/// The name is written as a JSON string, which is also a valid YAML double-quoted scalar, so
/// no name can break out of the document.
pub fn blank_flow_yaml(name: &str) -> String {
    let quoted_name = serde_json::to_string(name).unwrap_or_else(|_| format!("\"{DEFAULT_NAME}\""));
    format!(
        "version: \"1\"\nname: {quoted_name}\ngraph:\n  nodes:\n    - id: start\n      type: start\n      variables: []\n    \
         - id: end\n      type: end\n      outputs: []\n  edges:\n    - {{ source: start, target: end }}\n"
    )
}

/// Makes a blank task agent. Never reads a model setting and never calls a model.
///
/// # Errors
/// `InvalidInput` for a name longer than the app allows; storage errors.
pub fn create_blank_agent(database: &Database, name: Option<&str>) -> AppResult<Agent> {
    let name = name.map(str::trim).filter(|name| !name.is_empty()).unwrap_or(DEFAULT_NAME);
    database.create_agent(NewAgent {
        name: name.to_owned(),
        kind: AgentKind::Task,
        description: String::new(),
        flow_yaml: blank_flow_yaml(name),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::storage::models::AgentStatus;

    #[test]
    fn the_blank_flow_compiles_and_has_only_a_start_and_an_end() {
        let yaml = blank_flow_yaml("Weekly report");
        crate::flow::compile_flow(&yaml).unwrap();
        let summary = crate::flow::summarize_flow(&yaml).unwrap();
        assert!(summary.steps.iter().all(|step| step.id == "start" || step.id == "end"), "{:?}", summary.steps);
    }

    #[test]
    fn a_name_with_yaml_syntax_stays_a_name() {
        for name in ["Q&A: \"fast\"\nnext: line", "# not a comment", "- [x", "name: {a"] {
            let yaml = blank_flow_yaml(name);
            crate::flow::compile_flow(&yaml).unwrap_or_else(|error| panic!("{name:?}: {error}"));
        }
    }

    #[test]
    fn creating_a_blank_agent_saves_a_draft_task_agent() {
        let database = Database::open_in_memory().unwrap();
        let agent = create_blank_agent(&database, Some("  Invoice chaser  ")).unwrap();
        assert_eq!(agent.name, "Invoice chaser");
        assert_eq!(agent.kind, AgentKind::Task);
        assert_eq!(agent.status, AgentStatus::Draft);
        assert_eq!(agent.current_version, 1);
        assert_eq!(database.get_agent(&agent.id).unwrap().flow_yaml, agent.flow_yaml);
        crate::flow::compile_flow(&agent.flow_yaml).unwrap();
    }

    #[test]
    fn a_missing_or_blank_name_becomes_the_default() {
        let database = Database::open_in_memory().unwrap();
        assert_eq!(create_blank_agent(&database, None).unwrap().name, DEFAULT_NAME);
        assert_eq!(create_blank_agent(&database, Some("   ")).unwrap().name, DEFAULT_NAME);
        assert_eq!(database.list_agents().unwrap().len(), 2);
    }

    #[test]
    fn a_blank_agent_opens_in_the_nodes_view_with_its_two_steps() {
        let database = Database::open_in_memory().unwrap();
        let agent = create_blank_agent(&database, None).unwrap();
        let registry = crate::flow::draft_node_registry();
        let context = crate::agent_graph::GraphContext::new(&registry);
        let graph = crate::agent_graph::load_agent_graph(&database, &agent.id, None, &context).unwrap();
        let ids: Vec<&str> = graph.nodes.iter().map(|node| node.id.as_str()).collect();
        assert_eq!(ids, ["start", "end"]);
        assert_eq!(graph.edges.len(), 1);
    }
}
