//! The part of a draft that can run without a model: reading the example files, SQL, checks.
//!
//! A model step costs money and a step that sends or saves acts in the world, so a trial run
//! keeps only the deterministic steps (`excel-csv.*`, `duckdb.query`, `text-check`,
//! `rule-check`, `template-transform`, `ui-render.*`) and every step whose inputs come from only such steps.
//! Whatever reads a model step's answer is left out with it. The full trial also keeps the model steps on a made-up
//! model; an `agent` step there loses its tools, so it calls nothing and the checks after its answer are tried.

use std::collections::BTreeSet;

use serde_json::{json, Value as Json};

use crate::agent_builder::draft_audit::selectors_read;

/// Step kinds that run on the computer with no model and no side effect outside the run.
const KEPT_KINDS: &[&str] = &["duckdb.query", "text-check", "rule-check", "template-transform"];

/// An `agent` step: in the full trial it gives one made-up answer with its tools taken away (see [`as_trial_agent`]).
const AGENT_KIND: &str = "agent";

/// The fields of an `agent` step about its tools and what it keeps between runs: the trial step has none of them, so it
/// calls nothing, asks nobody and remembers nothing.
const AGENT_TOOL_FIELDS: &[&str] = &[
    "tools",
    "require_approval",
    "auto_approve",
    "ask_before_effects",
    "tool_context",
    "subagents",
    "skills",
    "learning",
    "long_term_memory",
    "memory",
    "retry_safe_tools",
    "max_tool_calls",
    "max_tool_calls_per_turn",
    "fallbacks",
];

/// An `agent` step as the full trial runs it: on the made-up model, without its tools, so it answers once and the steps
/// after it (a check of its answer, a step that writes it down) are tried on that answer.
fn as_trial_agent(node: &mut Json) {
    node["model"] = json!({ "provider": "openai", "name": "trial" });
    if let Some(fields) = node.as_object_mut() {
        for field in AGENT_TOOL_FIELDS {
            fields.remove(*field);
        }
    }
}

/// Id of the end step the trial adds, so the run has somewhere to finish.
const END_ID: &str = "dry_run_end";

/// A start input the trial gives a value.
#[derive(Debug, Clone, PartialEq)]
pub(super) struct StartInput {
    pub name: String,
    /// A `file` input takes an example file; any other gets `sample`.
    pub is_file: bool,
    pub label: String,
    pub sample: Json,
}

/// The document of a trial run and what it needs.
#[derive(Debug, Clone, PartialEq)]
pub(super) struct Subflow {
    pub yaml: String,
    /// The start inputs the kept steps read.
    pub inputs: Vec<StartInput>,
    /// The kept steps, `(id, kind)`, in document order.
    pub steps: Vec<(String, String)>,
}

/// What the trial keeps.
#[derive(Debug, Clone, Copy)]
pub(super) enum Mode<'a> {
    /// The steps that need no model (the old trial, and what the unit tests of it read).
    #[cfg_attr(not(test), allow(dead_code))]
    ModelFree,
    /// A run of the whole draft with a made-up model and the approvals passed: the model steps stay (their provider is
    /// swapped for the trial's), an approval is a step that approves, the plugin steps of the config stay when they
    /// send and change nothing.
    Full(&'a super::TrialConfig),
}

impl Mode<'_> {
    fn keeps(self, kind: &str) -> bool {
        match self {
            Mode::ModelFree => is_kept_kind(kind),
            Mode::Full(config) => {
                is_kept_kind(kind)
                    || kind == "llm"
                    || kind == AGENT_KIND
                    || kind == "human-input"
                    || runs_in_the_trial(kind, config)
            }
        }
    }
}

/// Whether a plugin step is run in the trial: it sends and changes nothing (`plugins::operations::sends`), and its plugin
/// reaches nothing outside the computer (the catalog gives it no network, no secret, no host and no program), so it
/// needs no credential and nobody sees what it does. A plugin the catalog does not list is run only when
/// `run_plugin_prefixes` names it. Item 378's rerun 8 (uc04): `pii-mask.mask` was left out of the trial by a list of five
/// plugins, and its `detect: [credit_card]` stopped every run of the saved agent.
pub(super) fn runs_in_the_trial(kind: &str, config: &super::TrialConfig) -> bool {
    let Some((plugin, _)) = kind.split_once('.') else { return false };
    if crate::plugins::operations::sends(kind) {
        return false;
    }
    match crate::plugins::active::plugin_reaches_nothing_outside(plugin) {
        Some(local) => local,
        None => config.run_plugin_prefixes.iter().any(|prefix| prefix == plugin),
    }
}

fn is_kept_kind(kind: &str) -> bool {
    // `ui-render` only shapes what the steps before it gave (no network, no file, no model), and
    // its own checks refuse a tile or card the draft got wrong: only a real run shows that.
    KEPT_KINDS.contains(&kind) || kind.starts_with("excel-csv.") || kind.starts_with("ui-render.")
}

/// The trial document of `flow_yaml`, or `None` when it has no `duckdb.query` step to try or
/// cannot be read.
#[cfg(test)]
pub(super) fn deterministic(flow_yaml: &str) -> Option<Subflow> {
    select(flow_yaml, Mode::ModelFree, &[], &[])
}

/// The trial document of `flow_yaml` for `mode`. The steps that read an input in `left_out_inputs` (no example file stands
/// for it) and the steps of a plugin in `left_out_plugins` (not installed, and the trial may not install it) are left out
/// with what reads them; the rest is tried. `None` when nothing is left to try.
pub(super) fn select(
    flow_yaml: &str,
    mode: Mode<'_>,
    left_out_inputs: &[String],
    left_out_plugins: &[String],
) -> Option<Subflow> {
    let mut document: Json = serde_saphyr::from_str(flow_yaml).ok()?;
    let graph = document.get("graph")?.as_object()?;
    let nodes = graph.get("nodes")?.as_array()?.clone();
    let edges = graph.get("edges").and_then(Json::as_array).cloned().unwrap_or_default();
    let id_of = |node: &Json| node.get("id").and_then(Json::as_str).unwrap_or_default().to_owned();
    let kind_of = |node: &Json| node.get("type").and_then(Json::as_str).unwrap_or_default().to_owned();

    // Out: every step that is not deterministic, then every step that reads one that is out.
    let of_a_left_out_plugin = |kind: &str| {
        kind.split_once('.').is_some_and(|(plugin, _)| left_out_plugins.iter().any(|left_out| left_out == plugin))
    };
    let mut out: BTreeSet<String> = nodes
        .iter()
        .filter(|node| {
            kind_of(node) != "start" && (!mode.keeps(&kind_of(node)) || of_a_left_out_plugin(&kind_of(node)))
        })
        .map(id_of)
        .collect();
    // A step that reads an input the trial has no file for (a deck, with only a workbook attached) is left out too.
    for node in &nodes {
        let reads_left_out = selectors_read(node).iter().any(|path| {
            path.first().map(String::as_str) == Some("start")
                && path.get(1).is_some_and(|name| left_out_inputs.contains(name))
        });
        if reads_left_out && kind_of(node) != "start" {
            out.insert(id_of(node));
        }
    }
    loop {
        let before = out.len();
        for node in &nodes {
            let id = id_of(node);
            if out.contains(&id) || kind_of(node) == "start" {
                continue;
            }
            let mut reads: BTreeSet<String> =
                selectors_read(node).into_iter().filter_map(|path| path.into_iter().next()).collect();
            reads.extend(node.get("parent").and_then(Json::as_str).map(str::to_owned));
            if reads.iter().any(|read| out.contains(read)) {
                out.insert(id);
            }
        }
        if out.len() == before {
            break;
        }
    }
    let kept: Vec<&Json> = nodes.iter().filter(|node| !out.contains(&id_of(node))).collect();
    let steps: Vec<(String, String)> =
        kept.iter().filter(|node| kind_of(node) != "start").map(|node| (id_of(node), kind_of(node))).collect();
    // The old trial was about the SQL of the draft; the full one tries every step it can run (a draft with no SQL has
    // steps that read each other's outputs too, and item 378's rerun 6 tried only the four of nine that had a query).
    let worth_trying = match mode {
        Mode::ModelFree => steps.iter().any(|(_, kind)| kind == "duckdb.query"),
        Mode::Full(_) => !steps.is_empty(),
    };
    if !worth_trying {
        return None;
    }
    let kept_ids: BTreeSet<String> = kept.iter().map(|node| id_of(node)).collect();

    // The start inputs the kept steps read.
    let start = kept.iter().find(|node| kind_of(node) == "start")?;
    let read_inputs: BTreeSet<String> = kept
        .iter()
        .filter(|node| kind_of(node) != "start")
        .flat_map(|node| selectors_read(node))
        .filter(|path| path.first().map(String::as_str) == Some("start"))
        .filter_map(|path| path.get(1).cloned())
        .collect();
    let variables: Vec<Json> = start
        .get("variables")
        .and_then(Json::as_array)
        .map(|variables| {
            variables
                .iter()
                .filter(|variable| {
                    variable.get("variable").and_then(Json::as_str).is_some_and(|name| read_inputs.contains(name))
                })
                .cloned()
                .collect()
        })
        .unwrap_or_default();
    let inputs: Vec<StartInput> = variables.iter().filter_map(start_input).collect();

    // Edges between kept steps, one for every read so each reads only what ran, and the start
    // for a step that would otherwise have no way in.
    let mut kept_edges: Vec<(String, String)> = Vec::new();
    for edge in &edges {
        let (Some(source), Some(target)) =
            (edge.get("source").and_then(Json::as_str), edge.get("target").and_then(Json::as_str))
        else {
            continue;
        };
        if kept_ids.contains(source) && kept_ids.contains(target) && edge.get("handle").is_none() {
            kept_edges.push((source.to_owned(), target.to_owned()));
        }
    }
    for node in kept.iter().filter(|node| kind_of(node) != "start") {
        let id = id_of(node);
        for read in selectors_read(node).into_iter().filter_map(|path| path.into_iter().next()) {
            if read != id && read != "start" && kept_ids.contains(&read) {
                kept_edges.push((read, id.clone()));
            }
        }
    }
    kept_edges.sort();
    kept_edges.dedup();
    let has_incoming: BTreeSet<&String> = kept_edges.iter().map(|(_, target)| target).collect();
    let mut entries: Vec<(String, String)> = steps
        .iter()
        .filter(|(id, _)| !has_incoming.contains(id))
        .map(|(id, _)| ("start".to_owned(), id.clone()))
        .collect();
    kept_edges.append(&mut entries);
    let has_outgoing: BTreeSet<String> = kept_edges.iter().map(|(source, _)| source.clone()).collect();
    let sinks: Vec<String> = steps.iter().map(|(id, _)| id.clone()).filter(|id| !has_outgoing.contains(id)).collect();
    kept_edges.extend(sinks.into_iter().map(|id| (id, END_ID.to_owned())));

    let mut new_nodes: Vec<Json> = kept
        .iter()
        .map(|node| {
            let mut node = (*node).clone();
            if kind_of(&node) == "start" {
                node["variables"] = Json::Array(variables.clone());
            }
            // The trial wants the flags a rule raises, not a failed step that hides which rule it was.
            if kind_of(&node) == "rule-check" {
                node["on_fail"] = json!("output");
            }
            if matches!(mode, Mode::Full(_)) {
                if kind_of(&node) == "llm" {
                    // The made-up model answers as `openai` (see `model`).
                    node["model"] = json!({ "provider": "openai", "name": "trial" });
                    if let Some(fields) = node.as_object_mut() {
                        fields.remove("fallbacks");
                    }
                }
                if kind_of(&node) == AGENT_KIND {
                    as_trial_agent(&mut node);
                }
                if kind_of(&node) == "human-input" {
                    // The person approves: a step that gives its text and goes on.
                    node = json!({ "id": id_of(&node), "type": "template-transform", "title": "Approved", "template": "approved" });
                }
            }
            node
        })
        .collect();
    new_nodes.push(json!({ "id": END_ID, "type": "end", "outputs": [] }));
    let new_edges: Vec<Json> =
        kept_edges.into_iter().map(|(source, target)| json!({ "source": source, "target": target })).collect();
    document["graph"] = json!({ "nodes": new_nodes, "edges": new_edges });
    let yaml = serde_saphyr::to_string(&document).ok()?;
    // Secrets only the left-out steps read are not asked for.
    let yaml = crate::agent_builder::unused_env::drop_unused_env(yaml);
    Some(Subflow { yaml, inputs, steps })
}

fn start_input(variable: &Json) -> Option<StartInput> {
    let name = variable.get("variable")?.as_str()?.to_owned();
    let kind = variable.get("type").and_then(Json::as_str).unwrap_or("text-input");
    let label = variable.get("label").and_then(Json::as_str).unwrap_or_default().to_owned();
    let hint = format!("{name} {label}").to_lowercase();
    let sample = if let Some(default) = variable.get("default").filter(|value| !value.is_null()) {
        default.clone()
    } else if kind == "number" {
        json!(1)
    } else if hint.contains("month") || hint.contains("bulan") {
        json!("2026-10")
    } else if hint.contains("year") || hint.contains("tahun") {
        json!("2026")
    } else if hint.contains("date") || hint.contains("tanggal") {
        json!("2026-10-01")
    } else {
        json!("sample")
    };
    Some(StartInput { name, is_file: matches!(kind, "file"), label, sample })
}
