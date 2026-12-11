//! Checks the product promise "it asks you before anything is sent": every step
//! that sends data out must sit behind a `human-input` step on every path that
//! reaches it.
//!
//! Which steps "send data out" is decided in [`super::sending`]: writing HTTP
//! methods, HTTP requests that carry values, plugin and tool steps that send,
//! and agents with sending tools they do not ask about first. A message that reaches only the
//! person's own team ([`super::internal_recipients`]) needs no approval.
//!
//! The check walks backwards from each sending step along incoming edges and
//! stops at `human-input` nodes. Reaching a scope entry (e.g. `iteration-start`)
//! continues from the container that owns the scope, so an approval placed
//! before a loop also covers the steps inside it. Reaching the workflow entry
//! without passing an approval means the step is unprotected.
//!
//! An approval only protects when a person answers it: an approval whose
//! `on_expire` answers with a button that leads to a sending step (without
//! another approval in between) sends without asking once the time runs out.
//! [`timeouts_that_send`] finds those; only `on_expire: stop` or a button
//! that does not lead to a send is allowed.

use std::collections::{HashMap, HashSet};

use graphrt_core::graph::{GraphNode, NodeIx};
use graphrt_core::Graph;
use serde::{Deserialize, Serialize};
use serde_json::Value as Json;

use super::internal_recipients::InternalRecipients;
use super::trusted_hosts::TrustedHosts;

const APPROVAL_KIND: &str = "human-input";
const HTTP_REQUEST_KIND: &str = "http-request";
const AGENT_KIND: &str = "agent";
const ON_EXPIRE_KEY: &str = "on_expire";
const STOP_ON_TIMEOUT: &str = "stop";
/// The button graphrt's `human-input` node offers when the step sets none.
const DEFAULT_ACTION: &str = "submit";

/// What an approval step's `on_expire` setting says.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum TimeoutChoice {
    /// `on_expire: stop`, or no setting: the run stops.
    Stop,
    /// Answer with this button of the step.
    Answer(String),
    /// Names something that is not a button of the step (the run stops).
    UnknownAction,
}

/// An approval step whose time limit answers with a button that leads to a send.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct TimeoutSend {
    pub approval_node_id: String,
    pub approval_label: String,
    pub action: String,
    /// Title (or id) of the first sending step that button leads to.
    pub sending_step_label: String,
}

/// A sending step that some path reaches without an approval.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UnapprovedStep {
    pub node_id: String,
    /// Title (or id) of the step.
    pub label: String,
    /// Set for a lookup whose only problem is that its host is not trusted:
    /// trusting this host (`host` or `host:port`) makes it read.
    pub trustable_host: Option<String>,
}

/// Titles (or ids) of sending steps that some path reaches without an approval.
pub(super) fn unapproved_sending_steps(graph: &Graph, trusted: &TrustedHosts) -> Vec<String> {
    unapproved_sending_nodes(graph, trusted).into_iter().map(step_label).collect()
}

/// The sending steps that some path reaches without an approval, with the host to trust where that would do.
pub(super) fn unapproved_steps(graph: &Graph, trusted: &TrustedHosts) -> Vec<UnapprovedStep> {
    let unvetted = super::sending::unvetted_output_node_ids(graph);
    unapproved_sending_nodes(graph, trusted)
        .into_iter()
        .map(|node| {
            let carries_unvetted = super::sending::passes_on_unvetted_output(&node.kind, &node.doc.config, &unvetted);
            let trustable_host = (&*node.kind == HTTP_REQUEST_KIND && !carries_unvetted)
                .then(|| {
                    super::sending::check_http_request(&node.doc.config, trusted).trustable_host().map(str::to_owned)
                })
                .flatten();
            UnapprovedStep { node_id: node.id.to_string(), label: step_label(node), trustable_host }
        })
        .collect()
}

/// Node ids of the sending steps that some path reaches without an approval.
pub(super) fn unapproved_sending_node_ids(graph: &Graph, trusted: &TrustedHosts) -> Vec<String> {
    unapproved_sending_nodes(graph, trusted).into_iter().map(|node| node.id.to_string()).collect()
}

/// Ids of the `agent` steps that every path reaches through an approval step
/// (`human-input`): the person already decided there that the step may act.
pub(super) fn agent_steps_behind_approval(graph: &Graph) -> Vec<String> {
    (0..graph.nodes().len())
        .filter_map(|node_index| graph.node(node_index).map(|node| (node_index, node)))
        .filter(|(_, node)| &*node.kind == AGENT_KIND)
        .filter(|(node_index, _)| !reachable_without_approval(graph, *node_index))
        .map(|(_, node)| node.id.to_string())
        .collect()
}

/// Whether a node kind (with its config) sends data out, so it must sit behind an approval.
pub(super) fn is_sending_kind(kind: &str, config: &serde_json::Map<String, Json>, trusted: &TrustedHosts) -> bool {
    super::sending::is_sending_kind(kind, config, trusted)
}

/// `on_expire: stop` or `on_expire: { action: <id> }` of a `human-input` config (graphrt
/// refuses other forms; older documents are upgraded by [`super::migration`]).
pub(crate) fn read_timeout_choice(config: &serde_json::Map<String, Json>) -> TimeoutChoice {
    let action_id = match config.get(ON_EXPIRE_KEY) {
        None | Some(Json::Null) => return TimeoutChoice::Stop,
        Some(Json::String(text)) if text.trim() == STOP_ON_TIMEOUT => return TimeoutChoice::Stop,
        Some(Json::Object(choice)) => choice.get("action").and_then(Json::as_str),
        Some(_) => None,
    };
    match action_id {
        Some(action_id) if read_action_ids(config).iter().any(|known_id| known_id == action_id) => {
            TimeoutChoice::Answer(action_id.to_owned())
        }
        _ => TimeoutChoice::UnknownAction,
    }
}

/// What a button of an approval step means, as the workflow itself declares it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ApprovalOutcome {
    /// The person says yes: go ahead.
    Approve,
    /// The person says no: do not.
    Reject,
}

impl ApprovalOutcome {
    fn parse(word: &str) -> Option<Self> {
        match word {
            "approve" => Some(Self::Approve),
            "reject" => Some(Self::Reject),
            _ => None,
        }
    }
}

/// The meaning each button of a `human-input` step declares with `outcome: approve|reject` on the
/// action (`actions: [{ id: send, title: Send, outcome: approve }]`). Only what is written there
/// counts, never the button's id or title; a button without the key, or with another word, has no
/// entry, so a choice or a form step is never taken for an approval. graphrt ignores the key.
pub(crate) fn read_button_outcomes(config: &serde_json::Map<String, Json>) -> HashMap<String, ApprovalOutcome> {
    let Some(actions) = config.get("actions").and_then(Json::as_array) else { return HashMap::new() };
    actions
        .iter()
        .filter_map(|action| {
            let id = action.get("id").and_then(Json::as_str)?;
            let outcome = action.get("outcome").and_then(Json::as_str).and_then(ApprovalOutcome::parse)?;
            Some((id.to_owned(), outcome))
        })
        .collect()
}

/// A button whose `outcome` is neither `approve` nor `reject`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct InvalidOutcome {
    pub approval_node_id: String,
    pub approval_label: String,
    pub action: String,
    /// What was written, as text (`null` for an empty value).
    pub value: String,
}

/// Buttons of approval steps that write an `outcome` other than `approve` or `reject`. A button
/// without `outcome` is fine: it is a choice, not a yes or a no.
pub(crate) fn invalid_outcomes(graph: &Graph) -> Vec<InvalidOutcome> {
    (0..graph.nodes().len())
        .filter_map(|node_index| graph.node(node_index))
        .filter(|node| &*node.kind == APPROVAL_KIND)
        .flat_map(|node| {
            let actions = node.doc.config.get("actions").and_then(Json::as_array).cloned().unwrap_or_default();
            actions.into_iter().filter_map(move |action| {
                let written = action.get("outcome")?;
                if written.as_str().and_then(ApprovalOutcome::parse).is_some() {
                    return None;
                }
                Some(InvalidOutcome {
                    approval_node_id: node.id.to_string(),
                    approval_label: step_label(node),
                    action: action.get("id").and_then(Json::as_str).unwrap_or_default().to_owned(),
                    value: written.as_str().map_or_else(|| written.to_string(), str::to_owned),
                })
            })
        })
        .collect()
}

/// Button ids of a `human-input` step; graphrt adds `submit` when none are set.
fn read_action_ids(config: &serde_json::Map<String, Json>) -> Vec<String> {
    let action_ids: Vec<String> = config
        .get("actions")
        .and_then(Json::as_array)
        .map(|actions| {
            actions.iter().filter_map(|action| action.get("id").and_then(Json::as_str).map(str::to_owned)).collect()
        })
        .unwrap_or_default();
    if action_ids.is_empty() {
        vec![DEFAULT_ACTION.to_owned()]
    } else {
        action_ids
    }
}

/// Approval steps whose `on_expire` answer leads to a sending step.
pub(crate) fn timeouts_that_send(graph: &Graph, trusted: &TrustedHosts) -> Vec<TimeoutSend> {
    (0..graph.nodes().len())
        .filter_map(|node_index| graph.node(node_index).map(|node| (node_index, node)))
        .filter(|(_, node)| &*node.kind == APPROVAL_KIND)
        .filter_map(|(node_index, node)| {
            let TimeoutChoice::Answer(action) = read_timeout_choice(&node.doc.config) else { return None };
            let sending_step = first_send_after_action(graph, node_index, &action, trusted)?;
            Some(TimeoutSend {
                approval_node_id: node.id.to_string(),
                approval_label: step_label(node),
                action,
                sending_step_label: step_label(sending_step),
            })
        })
        .collect()
}

/// The first sending step reached forwards from the `action` exit of `approval`,
/// stopping at other approvals (they are checked on their own). Entering a loop
/// visits its body; any step inside a loop also continues after the loop.
fn first_send_after_action<'graph>(
    graph: &'graph Graph,
    approval: NodeIx,
    action: &str,
    trusted: &TrustedHosts,
) -> Option<&'graph GraphNode> {
    let unvetted = super::sending::unvetted_output_node_ids(graph);
    let internal = super::internal_recipients::current();
    let mut pending: Vec<NodeIx> = targets_of(graph, approval, Some(action));
    let mut visited = HashSet::new();
    while let Some(node_index) = pending.pop() {
        if !visited.insert(node_index) {
            continue;
        }
        let node = graph.node(node_index)?;
        if &*node.kind == APPROVAL_KIND {
            continue;
        }
        if needs_approval_before(&node.kind, &node.doc.config, &unvetted, trusted, &internal) {
            return Some(node);
        }
        pending.extend(targets_of(graph, node_index, None));
        if let Some(scope) = graph.scope_of(node_index) {
            pending.extend(scope.nodes.iter().copied());
        }
        if let Some(container) = node.parent {
            pending.extend(targets_of(graph, container, None));
        }
    }
    None
}

/// Targets of the edges leaving `node_index`, only those of exit `handle` when given.
fn targets_of(graph: &Graph, node_index: NodeIx, handle: Option<&str>) -> Vec<NodeIx> {
    graph
        .outgoing(node_index)
        .iter()
        .filter_map(|&edge_index| graph.edge(edge_index))
        .filter(|edge| handle.is_none_or(|handle| &*edge.handle == handle))
        .map(|edge| edge.target)
        .collect()
}

fn unapproved_sending_nodes<'graph>(graph: &'graph Graph, trusted: &TrustedHosts) -> Vec<&'graph GraphNode> {
    let unvetted = super::sending::unvetted_output_node_ids(graph);
    let internal = super::internal_recipients::current();
    (0..graph.nodes().len())
        .filter_map(|node_index| graph.node(node_index).map(|node| (node_index, node)))
        .filter(|(_, node)| needs_approval_before(&node.kind, &node.doc.config, &unvetted, trusted, &internal))
        .filter(|(node_index, _)| reachable_without_approval(graph, *node_index))
        .map(|(_, node)| node)
        .collect()
}

/// A sending step that reaches someone outside the person's own team, or a step reaching outside
/// that passes on `unvetted` output (see [`super::sending`]).
fn needs_approval_before(
    kind: &str,
    config: &serde_json::Map<String, Json>,
    unvetted: &HashSet<String>,
    trusted: &TrustedHosts,
    internal: &InternalRecipients,
) -> bool {
    super::sending::passes_on_unvetted_output(kind, config, unvetted)
        || (is_sending_kind(kind, config, trusted) && !internal.stays_inside(kind, config))
}

/// True when walking backwards from `target` can reach the workflow entry
/// without passing a `human-input` node.
fn reachable_without_approval(graph: &Graph, target: NodeIx) -> bool {
    let mut pending = vec![target];
    let mut visited = HashSet::new();
    while let Some(node_index) = pending.pop() {
        if !visited.insert(node_index) {
            continue;
        }
        let Some(node) = graph.node(node_index) else {
            continue;
        };
        if node_index != target && &*node.kind == APPROVAL_KIND {
            continue;
        }
        let predecessors: Vec<NodeIx> = graph
            .incoming(node_index)
            .iter()
            .filter_map(|&edge_index| graph.edge(edge_index))
            .map(|edge| edge.source)
            .collect();
        if !predecessors.is_empty() {
            pending.extend(predecessors);
            continue;
        }
        // No incoming edge: either a scope entry (keep walking from its
        // container) or the workflow entry (an unprotected path).
        match node.parent {
            Some(container) => pending.push(container),
            None => return true,
        }
    }
    false
}

fn step_label(node: &GraphNode) -> String {
    node.doc
        .title
        .as_deref()
        .map(str::trim)
        .filter(|title| !title.is_empty())
        .map_or_else(|| node.id.to_string(), str::to_owned)
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    fn config(value: Json) -> serde_json::Map<String, Json> {
        value.as_object().cloned().unwrap_or_default()
    }

    #[test]
    fn a_message_to_the_own_team_needs_no_approval_but_still_sends() {
        let team = InternalRecipients::parse(["acme.test"]).unwrap();
        let waits = |to: &str, unvetted: &[&str]| {
            let unvetted = unvetted.iter().map(|id| (*id).to_owned()).collect();
            let step = config(json!({ "to": to, "text": "{{#codex.text#}}" }));
            needs_approval_before("email.send_email", &step, &unvetted, &TrustedHosts::none(), &team)
        };
        assert!(!waits("ana@acme.test", &[]));
        assert!(waits("ana@acme.test, client@customer.test", &[]));
        // What a local CLI that may have run a command wrote still waits, team or not.
        assert!(waits("ana@acme.test", &["codex"]));
        let step = config(json!({ "to": "ana@acme.test" }));
        assert!(is_sending_kind("email.send_email", &step, &TrustedHosts::none()), "a trial run still leaves it out");
    }

    #[test]
    fn only_a_declared_outcome_counts() {
        let outcomes = read_button_outcomes(&config(json!({
            "actions": [
                {"id": "send", "title": "Send", "outcome": "approve"},
                {"id": "skip", "title": "Skip", "outcome": "reject"},
                {"id": "approve", "title": "Approve"},
                {"id": "maybe", "outcome": "later"},
                {"id": "odd", "outcome": 3}
            ]
        })));
        assert_eq!(outcomes.get("send"), Some(&ApprovalOutcome::Approve));
        assert_eq!(outcomes.get("skip"), Some(&ApprovalOutcome::Reject));
        // A button called "approve" without the key is not guessed.
        assert!(!outcomes.contains_key("approve") && !outcomes.contains_key("maybe") && !outcomes.contains_key("odd"));
        assert_eq!(outcomes.len(), 2);
    }

    #[test]
    fn a_step_without_actions_or_outcomes_has_none() {
        assert!(read_button_outcomes(&config(json!({"prompt": "Pick one"}))).is_empty());
        assert!(read_button_outcomes(&config(json!({"actions": "nope"}))).is_empty());
        assert!(read_button_outcomes(&config(json!({"actions": [{"id": "a"}, {"outcome": "approve"}]}))).is_empty());
    }
}
