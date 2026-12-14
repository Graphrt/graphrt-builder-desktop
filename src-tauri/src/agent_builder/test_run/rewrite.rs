//! The document a test run executes: the agent's own document with the parts that must not
//! happen for real taken out.
//!
//! - A step that sends (`flow::is_sending_node`: a writing HTTP request, a plugin operation that
//!   sends or changes something...) is replaced by a step that writes what it would send. It is
//!   so in both modes: a test never sends.
//! - An "ask me first" step is replaced by one that goes on, on the branch that reaches a step
//!   that would send (the person is shown what would be sent instead).
//! - In [`Mode::Fixture`], a step that reads from outside (HTTP lookup, plugin read, knowledge,
//!   another agent) is taken out and what it gave comes from the start inputs instead (a sample
//!   built from what the steps after it read), and every model step runs on the fixture model.
//!   A lookup that carries values to a host the person has not trusted gets its sample in
//!   [`Mode::Real`] too.
//!
//! The rewrite keeps every other step as it is, so what runs is the agent's own steps.

use std::collections::{BTreeSet, HashMap, HashSet, VecDeque};

use serde::{Deserialize, Serialize};
use serde_json::{json, Map, Value as Json};

use super::super::data_source::Kind;
use super::super::draft_audit::selectors_read;
use super::fixture;
use crate::flow::TrustedHosts;

/// How a test run gets its data and its answers.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Mode {
    /// Sample data and a fixture model: no network read, no model call, no cost.
    Fixture,
    /// The agent's real reads and real models; sending is still only previewed.
    Real,
}

/// What a step does in the test run.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Role {
    /// Runs as it is.
    Real,
    /// Runs on sample data or the fixture model.
    Fixture,
    /// Shows what it would send; sends nothing.
    DryRun,
    /// An "ask me first" step: goes on without asking.
    Approval,
}

/// One step of the agent as the test run treats it.
#[derive(Debug, Clone, PartialEq)]
pub(in crate::agent_builder) struct PlanStep {
    pub id: String,
    pub title: String,
    pub kind: String,
    pub role: Role,
    /// Taken out of the document: a sample stands in for what it would give.
    pub replaced: bool,
}

/// The document to run and what it needs.
#[derive(Debug, Clone, PartialEq)]
pub(in crate::agent_builder) struct Plan {
    pub yaml: String,
    pub steps: Vec<PlanStep>,
    /// The value of each start input that is not a file, by name: sample inputs and the data of
    /// the sources taken out.
    pub inputs: Vec<(String, Json)>,
    /// Names of the `file` start inputs, which need an example file.
    pub file_inputs: Vec<String>,
    /// Ids of the `end` steps, whose outputs are the result of the run.
    pub end_ids: Vec<String>,
}

/// Plugins that only work on the agent's own files on this computer: they read nothing from outside.
const LOCAL_PLUGIN_PREFIXES: &[&str] = &["excel-csv.", "duckdb.", "ui-render.", "pptx-template."];

/// Node kinds that call a model.
const MODEL_KINDS: &[&str] = &["llm", "agent", "question-classifier", "parameter-extractor"];

/// Fields of a step that never say what it sends.
const PREVIEW_SKIPPED_KEYS: &[&str] =
    &["id", "type", "title", "desc", "model", "authorization", "headers", "timeout", "retry", "parent", "on_fail"];

/// Most lines the preview of a step has, and the longest line.
const MAX_PREVIEW_LINES: usize = 12;
const MAX_PREVIEW_LINE_CHARS: usize = 600;

/// Name of the start input that holds what the removed step `id` gave.
fn fixture_input_name(id: &str) -> String {
    format!("fixture_{id}")
}

fn kind_of(node: &Json) -> &str {
    node.get("type").and_then(Json::as_str).unwrap_or_default()
}

fn id_of(node: &Json) -> &str {
    node.get("id").and_then(Json::as_str).unwrap_or_default()
}

fn is_local_plugin(kind: &str) -> bool {
    LOCAL_PLUGIN_PREFIXES.iter().any(|prefix| kind.starts_with(prefix))
}

/// Whether the step reads from outside the computer or the agent's files (and sends nothing).
fn is_outside_read(kind: &str) -> bool {
    matches!(kind, "http-request" | "knowledge-retrieval" | "tool") || (kind.contains('.') && !is_local_plugin(kind))
}

/// Whether an HTTP step only looks something up (GET / HEAD / OPTIONS).
fn is_lookup(node: &Json) -> bool {
    kind_of(node) == "http-request"
        && node
            .get("method")
            .and_then(Json::as_str)
            .is_none_or(|method| ["get", "head", "options"].contains(&method.trim().to_lowercase().as_str()))
}

fn role_of(node: &Json, mode: Mode, trusted: &TrustedHosts, previewed: &[String], local_writes: bool) -> Role {
    let kind = kind_of(node);
    if kind == "human-input" {
        return Role::Approval;
    }
    // A step of a plugin the run cannot have is shown as what it would do, like a step that sends.
    if previewed.iter().any(|plugin| kind.strip_prefix(plugin.as_str()).is_some_and(|rest| rest.starts_with('.'))) {
        return Role::DryRun;
    }
    // A step of a plugin that works on the agent's own files writes below the work folder of the run, which the runner
    // gives it and which is thrown away: the check against the request lets it write, as a real run does, so the file the
    // request asks for is there to be judged (item 378's rerun 9, uc06 and uc09: "no .xlsx file was written", the
    // workbook steps having been shown as what they would do).
    if local_writes && is_local_plugin(kind) {
        return Role::Real;
    }
    let config: Map<String, Json> = node.as_object().cloned().unwrap_or_default();
    let sends = !matches!(kind, "start" | "end" | "answer") && crate::flow::is_sending_node(kind, &config, trusted);
    // A lookup that carries values to a host the person has not trusted is not made, even for
    // real: its sample stands in, so what comes after it still runs.
    if sends && is_lookup(node) {
        return Role::Fixture;
    }
    if sends {
        return Role::DryRun;
    }
    if mode == Mode::Fixture && (MODEL_KINDS.contains(&kind) || is_outside_read(kind)) {
        return Role::Fixture;
    }
    Role::Real
}

/// The document of a test run of `flow_yaml`.
///
/// # Errors
/// A sentence when the document cannot be read.
pub(in crate::agent_builder) fn plan(
    flow_yaml: &str,
    mode: Mode,
    trusted: &TrustedHosts,
    source: Option<Kind>,
) -> Result<Plan, String> {
    plan_previewing(flow_yaml, mode, trusted, source, &[])
}

/// [`plan`] with the steps of the plugins `previewed` (names, such as `local-files`) shown as what they would do
/// instead of run: the check against the request runs an agent whose plugin the app may not install by itself.
///
/// # Errors
/// A sentence when the document cannot be read.
pub(in crate::agent_builder) fn plan_previewing(
    flow_yaml: &str,
    mode: Mode,
    trusted: &TrustedHosts,
    source: Option<Kind>,
    previewed: &[String],
) -> Result<Plan, String> {
    plan_with(flow_yaml, mode, trusted, source, previewed, false)
}

/// The plan of the check against the request: a real run ([`Mode::Real`]) in which the steps of the plugins that work
/// on the agent's own files really write them, below the work folder of the run (`runner`), where the check reads what
/// was made. Everything that reaches outside is still only shown.
///
/// # Errors
/// A sentence when the document cannot be read.
pub(in crate::agent_builder) fn plan_for_check(
    flow_yaml: &str,
    trusted: &TrustedHosts,
    previewed: &[String],
) -> Result<Plan, String> {
    plan_with(flow_yaml, Mode::Real, trusted, None, previewed, true)
}

fn plan_with(
    flow_yaml: &str,
    mode: Mode,
    trusted: &TrustedHosts,
    source: Option<Kind>,
    previewed: &[String],
    local_writes: bool,
) -> Result<Plan, String> {
    let mut document: Json =
        serde_saphyr::from_str(flow_yaml).map_err(|error| format!("the agent's steps cannot be read ({error})"))?;
    let graph = document.get("graph").and_then(Json::as_object).ok_or("the agent has no steps")?;
    let nodes: Vec<Json> = graph.get("nodes").and_then(Json::as_array).cloned().unwrap_or_default();
    let edges: Vec<Json> = graph.get("edges").and_then(Json::as_array).cloned().unwrap_or_default();

    let roles: HashMap<String, Role> = nodes
        .iter()
        .map(|node| (id_of(node).to_owned(), role_of(node, mode, trusted, previewed, local_writes)))
        .collect();
    let is_removed = |id: &str| {
        roles.get(id) == Some(&Role::Fixture)
            && nodes.iter().any(|node| id_of(node) == id && is_outside_read(kind_of(node)))
    };
    let removed: BTreeSet<String> = roles.keys().filter(|id| is_removed(id)).cloned().collect();

    let steps: Vec<PlanStep> = nodes
        .iter()
        .filter(|node| !matches!(kind_of(node), "start" | "end"))
        .map(|node| PlanStep {
            id: id_of(node).to_owned(),
            title: node
                .get("title")
                .and_then(Json::as_str)
                .filter(|title| !title.trim().is_empty())
                .map_or_else(|| crate::flow::node_kind_title(kind_of(node)), str::to_owned),
            kind: kind_of(node).to_owned(),
            role: roles.get(id_of(node)).copied().unwrap_or(Role::Real),
            replaced: removed.contains(id_of(node)),
        })
        .collect();

    // What the steps after a removed step read of it: the shape of its sample.
    let mut fixtures: Vec<(String, Json)> = Vec::new();
    for id in &removed {
        let reads: Vec<Vec<String>> = nodes
            .iter()
            .filter(|node| !removed.contains(id_of(node)))
            .flat_map(selectors_read)
            .filter(|path| path.first() == Some(id) && path.len() > 2)
            .map(|path| path[2..].to_vec())
            .collect();
        fixtures.push((fixture_input_name(id), fixture::source_sample(&reads, source)));
    }

    let mut new_nodes: Vec<Json> = Vec::new();
    let mut file_inputs = Vec::new();
    let mut samples: Vec<(String, Json)> = Vec::new();
    for node in &nodes {
        let id = id_of(node);
        if removed.contains(id) {
            continue;
        }
        let mut node = node.clone();
        match roles.get(id).copied().unwrap_or(Role::Real) {
            Role::DryRun => node = dry_run_node(&node),
            Role::Approval => node = approval_node(&node),
            Role::Fixture => use_fixture_model(&mut node),
            Role::Real => {}
        }
        if kind_of(&node) == "start" {
            let variables = node.get("variables").and_then(Json::as_array).cloned().unwrap_or_default();
            for variable in &variables {
                let name = variable.get("variable").and_then(Json::as_str).unwrap_or_default().to_owned();
                if matches!(variable.get("type").and_then(Json::as_str), Some("file" | "file-list")) {
                    file_inputs.push(name);
                } else if let Some(sample) = sample_input(variable) {
                    samples.push((name, sample));
                }
            }
            let mut variables = variables;
            variables.extend(fixtures.iter().map(
                |(name, _)| json!({ "variable": name, "type": "json", "required": false, "label": "Sample data" }),
            ));
            node["variables"] = Json::Array(variables);
        }
        new_nodes.push(node);
    }

    let new_edges = rewrite_edges(&edges, &nodes, &roles, &removed);
    // A branch only an approval's other way led to has no way in now: its steps would be waited for forever by a step
    // that joins the branches (item 378's uc09: the aggregator of the report status never ran, so the trial said the
    // agent made nothing).
    let (mut new_nodes, new_edges) = without_branches_cut_off(&nodes, &edges, new_nodes, new_edges);
    for node in &mut new_nodes {
        for id in &removed {
            rewrite_refs(node, id, &fixture_input_name(id));
        }
    }
    document["graph"] = json!({ "nodes": new_nodes, "edges": new_edges });
    let yaml =
        serde_saphyr::to_string(&document).map_err(|error| format!("the test steps cannot be written ({error})"))?;
    let yaml = crate::agent_builder::unused_env::drop_unused_env(yaml);

    let mut inputs = samples;
    inputs.extend(fixtures);
    let end_ids = nodes.iter().filter(|node| kind_of(node) == "end").map(|node| id_of(node).to_owned()).collect();
    Ok(Plan { yaml, steps, inputs, file_inputs, end_ids })
}

/// The ids of the steps that can run: `start`, the steps inside a loop or an iteration, and what the edges lead to.
fn reachable(nodes: &[Json], edges: &[Json]) -> HashSet<String> {
    let mut seen: HashSet<String> = nodes
        .iter()
        .filter(|node| {
            matches!(kind_of(node), "start" | "iteration-start" | "loop-start") || node.get("parent").is_some()
        })
        .map(|node| id_of(node).to_owned())
        .collect();
    let mut queue: VecDeque<String> = seen.iter().cloned().collect();
    while let Some(current) = queue.pop_front() {
        for edge in edges.iter().filter(|edge| edge.get("source").and_then(Json::as_str) == Some(current.as_str())) {
            if let Some(target) = edge.get("target").and_then(Json::as_str) {
                if seen.insert(target.to_owned()) {
                    queue.push_back(target.to_owned());
                }
            }
        }
    }
    seen
}

/// The steps and edges of the test document without the steps that the original document reaches and the rewritten one
/// no longer does (the way an approval did not take), and the edges that touch them. A step the original never
/// reached stays as it was.
fn without_branches_cut_off(
    original_nodes: &[Json],
    original_edges: &[Json],
    nodes: Vec<Json>,
    edges: Vec<Json>,
) -> (Vec<Json>, Vec<Json>) {
    let before = reachable(original_nodes, original_edges);
    let after = reachable(&nodes, &edges);
    let cut_off: HashSet<String> = nodes
        .iter()
        .map(|node| id_of(node).to_owned())
        .filter(|id| before.contains(id) && !after.contains(id))
        .collect();
    if cut_off.is_empty() {
        return (nodes, edges);
    }
    // A step something still reads (a step that joins the branches takes the first value it finds) stays, with no edge:
    // the document would not compile without it, and it never runs.
    let read: HashSet<String> = nodes
        .iter()
        .filter(|node| !cut_off.contains(id_of(node)))
        .flat_map(selectors_read)
        .filter_map(|path| path.into_iter().next())
        .collect();
    let nodes = nodes.into_iter().filter(|node| !cut_off.contains(id_of(node)) || read.contains(id_of(node))).collect();
    let edges = edges
        .into_iter()
        .filter(|edge| {
            let end = |key: &str| edge.get(key).and_then(Json::as_str).is_some_and(|id| cut_off.contains(id));
            !end("source") && !end("target")
        })
        .collect();
    (nodes, edges)
}

/// Edges of the test document: an approval goes on along the branch that leads to a step that
/// would send, a removed step is bypassed (its predecessors reach its successors) and a step
/// that was replaced has no branches.
fn rewrite_edges(
    edges: &[Json],
    nodes: &[Json],
    roles: &HashMap<String, Role>,
    removed: &BTreeSet<String>,
) -> Vec<Json> {
    let pair = |edge: &Json| {
        (
            edge.get("source").and_then(Json::as_str).unwrap_or_default().to_owned(),
            edge.get("target").and_then(Json::as_str).unwrap_or_default().to_owned(),
            edge.get("handle").and_then(Json::as_str).map(str::to_owned),
        )
    };
    let all: Vec<(String, String, Option<String>)> = edges.iter().map(pair).collect();
    let sends: HashSet<&str> =
        roles.iter().filter(|(_, role)| **role == Role::DryRun).map(|(id, _)| id.as_str()).collect();
    let reaches_send = |from: &str| {
        let mut seen: HashSet<&str> = HashSet::new();
        let mut queue: VecDeque<&str> = VecDeque::from([from]);
        while let Some(current) = queue.pop_front() {
            if sends.contains(current) {
                return true;
            }
            if !seen.insert(current) {
                continue;
            }
            queue.extend(all.iter().filter(|(source, ..)| source == current).map(|(_, target, _)| target.as_str()));
        }
        false
    };

    let mut kept: Vec<(String, String, Option<String>)> = Vec::new();
    for node in nodes {
        let id = id_of(node);
        let outgoing: Vec<&(String, String, Option<String>)> = all.iter().filter(|(source, ..)| source == id).collect();
        match roles.get(id) {
            Some(Role::Approval) => {
                let declined = |handle: &Option<String>| {
                    handle.as_deref().is_some_and(|handle| {
                        ["cancel", "skip", "no", "reject", "stop", "decline"].contains(&handle.to_lowercase().as_str())
                    })
                };
                let chosen = outgoing
                    .iter()
                    .find(|(_, target, _)| reaches_send(target))
                    .or_else(|| outgoing.iter().find(|(_, _, handle)| !declined(handle)))
                    .or(outgoing.first());
                // Every edge of the way taken goes on: an approval that starts two steps ("approve" leads to the summary
                // workbook and to the checks) starts both (item 378's rerun 9, uc09: the check kept one and the workbook
                // of the other was never written).
                let way = chosen.map(|(_, _, handle)| handle.clone());
                kept.extend(
                    outgoing
                        .iter()
                        .filter(|(_, _, handle)| way.as_ref() == Some(handle))
                        .map(|(source, target, _)| (source.clone(), target.clone(), None)),
                );
            }
            Some(Role::DryRun) => {
                kept.extend(outgoing.iter().map(|(source, target, _)| (source.clone(), target.clone(), None)));
            }
            _ => kept.extend(outgoing.into_iter().cloned()),
        }
    }
    // Bypass the removed steps: a step that led to one leads to the steps after it that stay, however many removed steps
    // follow each other (item 378's rerun 11, uc07: three fetches in a row, taken out one at a time in the order of their
    // names, cut the loop body off the approval before it, so the loop made nothing and the step after it read `null`).
    let leads_to = |from: &str| -> Vec<(String, Option<String>)> {
        let mut found: Vec<(String, Option<String>)> = Vec::new();
        for (_, target, handle) in kept.iter().filter(|(source, ..)| source == from) {
            let mut seen: HashSet<&str> = HashSet::new();
            let mut pending: Vec<&str> = vec![target.as_str()];
            while let Some(next) = pending.pop() {
                if !removed.contains(next) {
                    let reached = (next.to_owned(), handle.clone());
                    if !found.contains(&reached) {
                        found.push(reached);
                    }
                } else if seen.insert(next) {
                    pending.extend(kept.iter().filter(|(source, ..)| source == next).map(|(_, to, _)| to.as_str()));
                }
            }
        }
        found
    };
    let sources: BTreeSet<String> =
        kept.iter().map(|(source, ..)| source.clone()).filter(|source| !removed.contains(source)).collect();
    let bypassed: Vec<(String, String, Option<String>)> = sources
        .iter()
        .flat_map(|source| leads_to(source).into_iter().map(|(target, handle)| (source.clone(), target, handle)))
        .filter(|(source, target, _)| source != target)
        .collect();
    let mut kept = bypassed;
    kept.sort();
    kept.dedup();
    kept.into_iter()
        .map(|(source, target, handle)| match handle {
            Some(handle) => json!({ "source": source, "target": target, "handle": handle }),
            None => json!({ "source": source, "target": target }),
        })
        .collect()
}

/// Replaces `{{#id.output.rest#}}` and `[id, output, rest]` by a read of the start input `input`.
fn rewrite_refs(value: &mut Json, id: &str, input: &str) {
    match value {
        Json::String(text) => {
            let opening = format!("{{{{#{id}.");
            if text.contains(&opening) {
                let mut result = String::new();
                let mut rest = text.as_str();
                while let Some(position) = rest.find(&opening) {
                    result.push_str(&rest[..position]);
                    let after = &rest[position + opening.len()..];
                    let end = after.find("#}}").unwrap_or(after.len());
                    let path = &after[..end];
                    // Drop the output name (`json`, `data`...): the start input holds it whole.
                    let tail = path.split_once('.').map(|(_, tail)| tail);
                    match tail {
                        Some(tail) => result.push_str(&format!("{{{{#start.{input}.{tail}#}}}}")),
                        None => result.push_str(&format!("{{{{#start.{input}#}}}}")),
                    }
                    rest = &after[(end + 3).min(after.len())..];
                }
                result.push_str(rest);
                *text = result;
            }
        }
        Json::Array(items) => {
            let is_selector = items.len() >= 2
                && items.iter().all(Json::is_string)
                && items.first().and_then(Json::as_str) == Some(id);
            if is_selector {
                let mut selector: Vec<Json> = vec![json!("start"), json!(input)];
                selector.extend(items.iter().skip(2).cloned());
                *items = selector;
            } else {
                items.iter_mut().for_each(|item| rewrite_refs(item, id, input));
            }
        }
        Json::Object(fields) => fields.values_mut().for_each(|field| rewrite_refs(field, id, input)),
        _ => {}
    }
}

/// A model step that runs on the fixture model: its provider is replaced by the one the fixture
/// model is registered under.
fn use_fixture_model(value: &mut Json) {
    match value {
        Json::Object(fields) => {
            if let Some(Json::Object(model)) = fields.get_mut("model") {
                if model.contains_key("provider") {
                    model.insert("provider".to_owned(), json!(FIXTURE_PROVIDER));
                }
            }
            fields.values_mut().for_each(use_fixture_model);
        }
        Json::Array(items) => items.iter_mut().for_each(use_fixture_model),
        _ => {}
    }
}

/// The provider name the fixture model answers to.
pub(in crate::agent_builder) const FIXTURE_PROVIDER: &str = "openai";

/// A step that writes what the original would send.
fn dry_run_node(node: &Json) -> Json {
    let mut lines: Vec<String> = Vec::new();
    if let Some(fields) = node.as_object() {
        for (key, value) in fields {
            if PREVIEW_SKIPPED_KEYS.contains(&key.as_str()) {
                continue;
            }
            preview_lines(key, value, &mut lines);
        }
    }
    lines.truncate(MAX_PREVIEW_LINES);
    let mut variables: Vec<Json> = Vec::new();
    let mut template = String::new();
    for (index, line) in lines.iter().enumerate() {
        if index > 0 {
            template.push_str("{% raw %}\n{% endraw %}");
        }
        template.push_str(&jinja_line(line, &mut variables));
    }
    if template.is_empty() {
        template.push_str("{% raw %}(nothing to show){% endraw %}");
    }
    let mut step = json!({
        "id": id_of(node),
        "type": "template-transform",
        "title": node.get("title").cloned().unwrap_or_else(|| json!(crate::flow::node_kind_title(kind_of(node)))),
        "template": template,
        "variables": variables,
    });
    keep_scope(node, &mut step);
    step
}

/// The loop a step is in (`parent`) stays on the step that stands in for it: without it the stand-in is outside the
/// loop its edges lead into, and graphrt refuses the document ("edge ... crosses scopes", item 378's uc07: the trial
/// of an agent with an approval inside a loop could not run, so the check against the request had nothing to read).
fn keep_scope(original: &Json, stand_in: &mut Json) {
    if let Some(parent) = original.get("parent").filter(|parent| parent.is_string()) {
        stand_in["parent"] = parent.clone();
    }
}

/// An "ask me first" step that asks nothing.
fn approval_node(node: &Json) -> Json {
    let mut step = json!({
        "id": id_of(node),
        "type": "template-transform",
        "title": node.get("title").cloned().unwrap_or_else(|| json!("Approval")),
        "template": "{% raw %}approved in the test run{% endraw %}",
        "variables": [],
    });
    keep_scope(node, &mut step);
    step
}

/// `key: value` lines of the text fields of a step, below `key`; a value that reads a secret is left out.
fn preview_lines(key: &str, value: &Json, lines: &mut Vec<String>) {
    match value {
        Json::String(text) if !text.trim().is_empty() && !text.contains("{{#env.") => {
            let shown: String = text.chars().take(MAX_PREVIEW_LINE_CHARS).collect();
            lines.push(format!("{key}: {shown}"));
        }
        Json::Object(fields) => {
            for (name, inner) in fields {
                if !PREVIEW_SKIPPED_KEYS.contains(&name.as_str()) {
                    preview_lines(&format!("{key}.{name}"), inner, lines);
                }
            }
        }
        Json::Array(items) => {
            for (index, inner) in items.iter().enumerate() {
                preview_lines(&format!("{key}.{index}"), inner, lines);
            }
        }
        Json::Number(number) => lines.push(format!("{key}: {number}")),
        Json::Bool(flag) => lines.push(format!("{key}: {flag}")),
        _ => {}
    }
}

/// `text` as a Jinja template: its text as is, each `{{#a.b#}}` as a variable of `variables`.
fn jinja_line(text: &str, variables: &mut Vec<Json>) -> String {
    let mut template = String::new();
    let mut rest = text;
    while let Some(start) = rest.find("{{#") {
        let after = &rest[start + 3..];
        let Some(end) = after.find("#}}") else { break };
        if start > 0 {
            template.push_str(&raw(&rest[..start]));
        }
        let name = format!("v{}", variables.len());
        let selector: Vec<Json> = after[..end].split('.').map(|part| json!(part.trim())).collect();
        variables.push(json!({ "variable": name, "value_selector": selector }));
        template.push_str(&format!("{{{{ {name} }}}}"));
        rest = &after[end + 3..];
    }
    if !rest.is_empty() {
        template.push_str(&raw(rest));
    }
    template
}

fn raw(text: &str) -> String {
    format!("{{% raw %}}{}{{% endraw %}}", text.replace("{%", "{ %"))
}

/// A value for a start input the test run fills in (`None` for a file, which needs an example file).
fn sample_input(variable: &Json) -> Option<Json> {
    let kind = variable.get("type").and_then(Json::as_str).unwrap_or("text-input");
    if matches!(kind, "file" | "file-list") {
        return None;
    }
    if let Some(default) = variable.get("default").filter(|value| !value.is_null()) {
        return Some(default.clone());
    }
    let name = variable.get("variable").and_then(Json::as_str).unwrap_or_default();
    let label = variable.get("label").and_then(Json::as_str).unwrap_or_default();
    let hint = format!("{name} {label}").to_lowercase();
    Some(match kind {
        "number" => json!(1),
        "checkbox" => json!(true),
        "json" => json!({}),
        "select" => variable
            .get("options")
            .and_then(Json::as_array)
            .and_then(|options| options.first())
            .map(|first| first.get("value").cloned().unwrap_or_else(|| first.clone()))
            .unwrap_or_else(|| json!("contoh")),
        _ if hint.contains("month") || hint.contains("bulan") => json!("2026-10"),
        _ if hint.contains("year") || hint.contains("tahun") => json!("2026"),
        _ if hint.contains("date") || hint.contains("tanggal") => json!("2026-10-01"),
        _ if hint.contains("email") => json!("pelanggan@contoh.id"),
        _ if hint.contains("phone") || hint.contains("telp") || hint.contains("whatsapp") || hint.contains("nomor") => {
            json!("+6281234567890")
        }
        _ if hint.contains("area") || hint.contains("city") || hint.contains("kota") || hint.contains("lokasi") => {
            json!("Jakarta")
        }
        _ if hint.contains("name") || hint.contains("nama") => json!("Contoh Nama"),
        _ => json!("contoh"),
    })
}
