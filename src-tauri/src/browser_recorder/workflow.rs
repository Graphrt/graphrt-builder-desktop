//! The recorded workflow as the review screen shows and edits it.
//!
//! `browser-automation.record_stop` returns the workflow as YAML: a straight line of nodes
//! (`start`, `open`, the steps `s<n>` the person did, `close`, `answer`). The review screen
//! lists the steps, lets the person drop some, make a typed value a secret and rename the
//! workflow, and the app writes the result back as YAML. Nothing here runs a browser.

use std::collections::BTreeSet;

use serde::Serialize;
use serde_json::{json, Map, Value as Json};

use crate::error::{AppError, AppResult};

const PLUGIN_PREFIX: &str = "browser-automation.";
/// Template that reads input `<name>` of the start node: `{{#start.<name>#}}`.
const INPUT_OPEN: &str = "{{#start.";
const INPUT_CLOSE: &str = "#}}";
/// Keys of a target that name the element in words a person can read, best first.
const READABLE_KEYS: [&str; 5] = ["name", "label", "text", "placeholder", "test_id"];
/// Most steps and inputs a review lists (the plugin stops at 500 steps).
const MAX_LISTED: usize = 600;

/// One step of the recording, for the review list.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ReviewStep {
    /// Node id in the workflow (`s3`).
    pub id: String,
    /// Step number as `record_status` showed it while recording.
    pub n: u32,
    /// `click`, `type`, `press`, `select` or `wait_for`.
    pub op: String,
    /// How the element is named on the page (button text, field label, ...), when the target says.
    pub target: Option<String>,
    /// The key pressed (`press`) or the option chosen (`select`).
    pub detail: Option<String>,
    /// Only a CSS path finds the element: it breaks when the page is rebuilt.
    pub fragile: bool,
    /// The start input a typed value was turned into.
    pub input: Option<String>,
}

/// An input of the workflow (a value a run can be given).
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ReviewInput {
    pub name: String,
    pub label: String,
    /// Asked for at every run, never kept.
    pub secret: bool,
    /// What was typed while recording (never for a secret).
    pub default: Option<String>,
}

/// What the review screen lists.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Review {
    pub steps: Vec<ReviewStep>,
    pub inputs: Vec<ReviewInput>,
    /// Hosts the workflow opens pages on.
    pub hosts: Vec<String>,
}

/// What the person changed in the review.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Edits {
    /// Ids of steps to drop (`s3`); only recorded steps can go.
    pub remove_steps: Vec<String>,
    /// Inputs to turn into secrets: the recorded text is dropped.
    pub secret_inputs: Vec<String>,
    /// New name of the workflow.
    pub name: Option<String>,
}

fn parse(yaml: &str) -> AppResult<Map<String, Json>> {
    match serde_saphyr::from_str::<Json>(yaml) {
        Ok(Json::Object(document)) => Ok(document),
        Ok(_) => Err(AppError::Workflow("the recorded workflow is not a workflow document".into())),
        Err(error) => Err(AppError::Workflow(format!("could not read the recorded workflow: {error}"))),
    }
}

fn nodes_of(document: &Map<String, Json>) -> AppResult<&Vec<Json>> {
    document
        .get("graph")
        .and_then(|graph| graph.get("nodes"))
        .and_then(Json::as_array)
        .ok_or_else(|| AppError::Workflow("the recorded workflow has no steps".into()))
}

/// `3` for node id `s3`; `None` for every other id (`open`, `close_2`, `answer`).
fn step_number(id: &str) -> Option<u32> {
    let digits = id.strip_prefix('s')?;
    if digits.is_empty() || !digits.bytes().all(|byte| byte.is_ascii_digit()) {
        return None;
    }
    digits.parse().ok()
}

/// The input a template text reads, when the whole text is one `{{#start.<name>#}}`.
fn input_of(text: &str) -> Option<&str> {
    let name = text.strip_prefix(INPUT_OPEN)?.strip_suffix(INPUT_CLOSE)?;
    (!name.is_empty() && !name.contains(['{', '}', '#', '.'])).then_some(name)
}

fn readable_target(target: &Json) -> (Option<String>, bool) {
    let Some(target) = target.as_object() else { return (None, false) };
    for key in READABLE_KEYS {
        if let Some(text) = target.get(key).and_then(Json::as_str).filter(|text| !text.is_empty()) {
            return (Some(text.to_owned()), false);
        }
    }
    let only_css = target.keys().all(|key| key == "css" || key.ends_with("_raw")) && target.contains_key("css");
    (target.get("css").and_then(Json::as_str).map(str::to_owned), only_css)
}

fn review_step(node: &Map<String, Json>) -> Option<ReviewStep> {
    let id = node.get("id")?.as_str()?;
    let n = step_number(id)?;
    let op = node.get("type")?.as_str()?.strip_prefix(PLUGIN_PREFIX)?;
    let (target, fragile) = node.get("target").map(readable_target).unwrap_or((None, false));
    let detail = match op {
        "press" => node.get("key").and_then(Json::as_str).map(str::to_owned),
        "select" => node.get("option").and_then(Json::as_str).map(str::to_owned),
        _ => None,
    };
    let input = (op == "type").then(|| node.get("text").and_then(Json::as_str).and_then(input_of)).flatten();
    Some(ReviewStep {
        id: id.to_owned(),
        n,
        op: op.to_owned(),
        target,
        detail,
        fragile,
        input: input.map(str::to_owned),
    })
}

fn review_inputs(document: &Map<String, Json>) -> AppResult<Vec<ReviewInput>> {
    let Some(start) = nodes_of(document)?.iter().find(|node| node.get("id").and_then(Json::as_str) == Some("start"))
    else {
        return Ok(Vec::new());
    };
    let variables = start.get("variables").and_then(Json::as_array).map(Vec::as_slice).unwrap_or_default();
    Ok(variables
        .iter()
        .filter_map(Json::as_object)
        .filter_map(|variable| {
            let name = variable.get("variable")?.as_str()?.to_owned();
            let secret = variable.get("type").and_then(Json::as_str) == Some("secret");
            let label = variable.get("label").and_then(Json::as_str).unwrap_or(&name).to_owned();
            let default = if secret { None } else { variable.get("default").and_then(Json::as_str).map(str::to_owned) };
            Some(ReviewInput { name, label, secret, default })
        })
        .take(MAX_LISTED)
        .collect())
}

fn hosts_of(document: &Map<String, Json>) -> AppResult<Vec<String>> {
    let mut hosts = Vec::new();
    for node in nodes_of(document)? {
        let is_open = node.get("type").and_then(Json::as_str) == Some("browser-automation.open");
        let host = node.get("url").and_then(Json::as_str).and_then(|url| url::Url::parse(url).ok());
        if let (true, Some(host)) = (is_open, host.and_then(|url| url.host_str().map(str::to_owned))) {
            if !hosts.contains(&host) {
                hosts.push(host);
            }
        }
    }
    Ok(hosts)
}

/// The steps, inputs and hosts of a recorded workflow.
///
/// # Errors
/// `Workflow` when `yaml` is not a workflow document with steps.
pub fn review(yaml: &str) -> AppResult<Review> {
    let document = parse(yaml)?;
    let steps =
        nodes_of(&document)?.iter().filter_map(Json::as_object).filter_map(review_step).take(MAX_LISTED).collect();
    Ok(Review { steps, inputs: review_inputs(&document)?, hosts: hosts_of(&document)? })
}

/// The comment lines at the top of `yaml` (how it was recorded), kept when it is written again.
fn leading_comments(yaml: &str) -> String {
    yaml.lines().take_while(|line| line.trim_start().starts_with('#')).map(|line| format!("{line}\n")).collect()
}

/// Whether `{{#start.<name>#}}` appears anywhere in `nodes` other than the start node.
fn input_is_used(nodes: &[Json], name: &str) -> bool {
    let template = format!("{INPUT_OPEN}{name}{INPUT_CLOSE}");
    nodes
        .iter()
        .filter(|node| node.get("id").and_then(Json::as_str) != Some("start"))
        .any(|node| node.to_string().contains(&template))
}

/// `yaml` with `edits` applied: steps dropped (the nodes around them are joined again), inputs no
/// step reads any more removed, secrets made secret, the workflow renamed.
///
/// # Errors
/// `InvalidInput` for an id that is not a recorded step, an input that does not exist, an empty
/// workflow after the drops, or a workflow that is not one straight line; `Workflow` when it
/// cannot be read or written.
pub fn apply(yaml: &str, edits: &Edits) -> AppResult<String> {
    let mut document = parse(yaml)?;
    let Some(graph) = document.get_mut("graph").and_then(Json::as_object_mut) else {
        return Err(AppError::Workflow("the recorded workflow has no steps".into()));
    };
    let removed: BTreeSet<&str> = edits.remove_steps.iter().map(String::as_str).collect();
    if let Some(bad) = removed.iter().find(|id| step_number(id).is_none()) {
        return Err(AppError::InvalidInput(format!("{bad} is not a recorded step")));
    }
    let Some(Json::Array(nodes)) = graph.get_mut("nodes") else {
        return Err(AppError::Workflow("the recorded workflow has no steps".into()));
    };
    let known: BTreeSet<&str> = nodes.iter().filter_map(|node| node.get("id").and_then(Json::as_str)).collect();
    if let Some(missing) = removed.iter().find(|id| !known.contains(**id)) {
        return Err(AppError::InvalidInput(format!("there is no step {missing}")));
    }
    if !removed.is_empty() {
        nodes.retain(|node| !node.get("id").and_then(Json::as_str).is_some_and(|id| removed.contains(id)));
    }
    let ids: Vec<String> =
        nodes.iter().filter_map(|node| node.get("id").and_then(Json::as_str).map(str::to_owned)).collect();
    if !nodes.iter().any(|node| node.get("type").and_then(Json::as_str) == Some("browser-automation.open")) {
        return Err(AppError::InvalidInput("nothing is left to run: the workflow must open a page".into()));
    }
    apply_inputs(nodes, edits)?;
    if let Some(name) = edits.name.as_deref().map(str::trim).filter(|name| !name.is_empty()) {
        document.insert("name".into(), Json::String(name.to_owned()));
    }
    let Some(graph) = document.get_mut("graph").and_then(Json::as_object_mut) else {
        return Err(AppError::Workflow("the recorded workflow has no steps".into()));
    };
    if !removed.is_empty() {
        join_edges(graph, &ids)?;
    }
    let body = serde_saphyr::to_string(&Json::Object(document))
        .map_err(|error| AppError::Workflow(format!("could not write the workflow: {error}")))?;
    Ok(format!("{}{body}", leading_comments(yaml)))
}

/// Drops inputs nothing reads and turns the chosen ones into secrets.
fn apply_inputs(nodes: &mut [Json], edits: &Edits) -> AppResult<()> {
    let used: Vec<bool> = {
        let names: Vec<String> = nodes
            .iter()
            .find(|node| node.get("id").and_then(Json::as_str) == Some("start"))
            .and_then(|start| start.get("variables"))
            .and_then(Json::as_array)
            .map(|variables| {
                variables.iter().filter_map(|variable| variable.get("variable")?.as_str().map(str::to_owned)).collect()
            })
            .unwrap_or_default();
        names.iter().map(|name| input_is_used(nodes, name)).collect()
    };
    let Some(start) = nodes.iter_mut().find(|node| node.get("id").and_then(Json::as_str) == Some("start")) else {
        return Ok(());
    };
    let Some(start) = start.as_object_mut() else { return Ok(()) };
    let Some(Json::Array(variables)) = start.get_mut("variables") else {
        return match edits.secret_inputs.first() {
            Some(name) => Err(AppError::InvalidInput(format!("there is no input {name}"))),
            None => Ok(()),
        };
    };
    if let Some(unknown) = edits.secret_inputs.iter().find(|name| {
        !variables.iter().any(|variable| variable.get("variable").and_then(Json::as_str) == Some(name.as_str()))
    }) {
        return Err(AppError::InvalidInput(format!("there is no input {unknown}")));
    }
    let mut index = 0;
    variables.retain(|_| {
        let keep = used.get(index).copied().unwrap_or(true);
        index += 1;
        keep
    });
    for variable in variables.iter_mut().filter_map(Json::as_object_mut) {
        let is_chosen = variable
            .get("variable")
            .and_then(Json::as_str)
            .is_some_and(|name| edits.secret_inputs.iter().any(|chosen| chosen == name));
        if is_chosen {
            variable.insert("type".into(), json!("secret"));
            variable.insert("required".into(), json!(true));
            variable.remove("default");
        }
    }
    if variables.is_empty() {
        start.remove("variables");
    }
    Ok(())
}

/// Joins the remaining nodes in order. The recorder writes a straight line; a workflow with a
/// branch (someone edited it) is refused rather than rewired by guess.
fn join_edges(graph: &mut Map<String, Json>, ids: &[String]) -> AppResult<()> {
    let is_line = graph.get("edges").and_then(Json::as_array).is_some_and(|edges| {
        edges
            .iter()
            .all(|edge| edge.as_object().is_some_and(|edge| edge.keys().all(|key| key == "source" || key == "target")))
    });
    if !is_line {
        return Err(AppError::InvalidInput(
            "this workflow is not one straight line of steps, so steps cannot be dropped".into(),
        ));
    }
    let edges: Vec<Json> = ids.windows(2).map(|pair| json!({ "source": pair[0], "target": pair[1] })).collect();
    graph.insert("edges".into(), Json::Array(edges));
    Ok(())
}
