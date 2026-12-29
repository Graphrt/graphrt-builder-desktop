//! The model calls a workflow will make, read from its document, for an estimate with no
//! recording. Only what the document says is known: the literal text of the prompts (variables are
//! not expanded), the output limit and how often an agent may call its model. A recording of an
//! earlier run gives a far better figure. (The same reading as graphrt's `graphrt estimate`.)

use serde_json::{json, Value};

use crate::agent_graph::node_models::MODEL_STEP_KINDS;
use crate::error::{AppError, AppResult};

/// What an `agent` step does when `max_iterations` is not set.
const DEFAULT_AGENT_ITERATIONS: u64 = 10;

/// What the estimate needs to know about a step's model calls.
#[derive(Debug, Clone, PartialEq)]
pub struct DeclaredCall {
    pub node: String,
    pub model: String,
    pub prompt_chars: u64,
    pub max_output_tokens: Option<u64>,
    pub count: u64,
}

impl DeclaredCall {
    /// The call as the router's `POST /estimate` takes it. The step name stays on this side: the
    /// router answers in the order the calls were sent, and the estimate names them by position.
    pub fn to_json(&self) -> Value {
        let mut call = json!({
            "model": self.model,
            "prompt_chars": self.prompt_chars,
            "count": self.count,
        });
        if let (Some(max), Some(map)) = (self.max_output_tokens, call.as_object_mut()) {
            map.insert("max_output_tokens".into(), json!(max));
        }
        call
    }
}

/// `provider/name` as `name`: the router prices models by their name.
pub fn bare(model: &str) -> &str {
    model.rsplit_once('/').map_or(model, |(_, name)| name)
}

fn text_chars(value: &Value) -> u64 {
    match value {
        Value::String(text) => u64::try_from(text.chars().count()).unwrap_or(u64::MAX),
        Value::Array(items) => items.iter().map(text_chars).fold(0, u64::saturating_add),
        Value::Object(map) => map.values().map(text_chars).fold(0, u64::saturating_add),
        _ => 0,
    }
}

/// The model calls of a workflow, and the steps whose model is a variable (they cannot be
/// priced). `model` prices every call as if that model made it.
///
/// # Errors
/// `Workflow` when the document cannot be read.
pub fn declared_calls(flow_yaml: &str, model: Option<&str>) -> AppResult<(Vec<DeclaredCall>, Vec<String>)> {
    let workflow = graphrt_core::Workflow::parse(flow_yaml).map_err(|error| AppError::Workflow(error.to_string()))?;
    let mut calls = Vec::new();
    let mut skipped = Vec::new();
    for node in workflow.graph.nodes.iter().filter(|node| MODEL_STEP_KINDS.contains(&node.kind.as_str())) {
        let spec = node.config.get("model");
        let name = model.map(bare).or_else(|| spec.and_then(|m| m.get("name")).and_then(Value::as_str).map(bare));
        let Some(name) = name.filter(|name| !name.trim().is_empty() && !name.contains("{{")) else {
            skipped.push(node.id.to_string());
            continue;
        };
        let max_output_tokens = spec
            .and_then(|m| m.pointer("/completion_params/max_tokens"))
            .or_else(|| spec.and_then(|m| m.pointer("/completion_params/max_completion_tokens")))
            .and_then(Value::as_u64);
        let count = if node.kind == "agent" {
            node.config.get("max_iterations").and_then(Value::as_u64).unwrap_or(DEFAULT_AGENT_ITERATIONS).max(1)
        } else {
            1
        };
        let prompt_chars: u64 =
            node.config.iter().filter(|(key, _)| key.as_str() != "model").map(|(_, value)| text_chars(value)).sum();
        calls.push(DeclaredCall {
            node: node.id.to_string(),
            model: name.to_owned(),
            prompt_chars,
            max_output_tokens,
            count,
        });
    }
    Ok((calls, skipped))
}
