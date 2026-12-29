//! `graphrt estimate`: what a run costs, before it runs.
//!
//! What is sent is only the model of each call and its size: see [`super::outgoing`].

use serde::Serialize;
use serde_json::{json, Value};

use graphrt_record::Recording;

use super::declared::{bare, declared_calls};
use super::outgoing::{model_calls, sizes_only};
use super::router::PriceSource;
use super::Rupiah;
use crate::error::{AppError, AppResult};

/// What one model step is expected to cost.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct StepCost {
    pub step: String,
    pub model: String,
    /// How many calls the step makes.
    pub calls: u64,
    pub cost: Rupiah,
}

/// The estimate of a run.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CostEstimate {
    /// The figure comes from the tokens a recorded run really used (`true`), or from the document
    /// of the agent, which is rougher.
    pub from_recording: bool,
    pub total: Rupiah,
    pub steps: Vec<StepCost>,
    /// Steps whose model is a variable: they cannot be priced.
    pub not_priced: Vec<String>,
    /// The agent calls no model: it costs nothing in model spend.
    pub no_model_steps: bool,
}

/// The rows of the router's answer, named by the steps of `steps`, in the order they were sent.
/// The router answers one row per call sent, in order; any other number is an answer this app
/// cannot match to its steps.
fn step_costs(answer: &Value, steps: &[(String, String)]) -> AppResult<Vec<StepCost>> {
    let rows = answer.get("calls").and_then(Value::as_array).map_or(&[][..], Vec::as_slice);
    if rows.len() != steps.len() {
        return Err(not_understood());
    }
    Ok(rows
        .iter()
        .zip(steps)
        .map(|(row, (step, model))| StepCost {
            step: step.clone(),
            model: row.get("model").and_then(Value::as_str).map_or_else(|| model.clone(), str::to_owned),
            calls: row.get("count").and_then(Value::as_u64).unwrap_or(1),
            cost: Rupiah::from_span(row.get("cost")),
        })
        .collect())
}

fn not_understood() -> AppError {
    AppError::Model("the Graphrt router answered an estimate this app does not understand".into())
}

/// Estimates one run of `flow_yaml`. With `recording` (the text of an earlier run's recording) the
/// figure comes from its tokens; `model` prices every call as if that model made it.
///
/// Only model names and the size of each call leave ([`super::outgoing::sizes_only`]); no step
/// name, prompt or answer. The step names shown come from this side, by position.
///
/// # Errors
/// `Workflow` for a document that cannot be read, `Internal` for a recording that cannot be read
/// (then nothing is sent), `Model` when the router cannot answer.
pub async fn estimate(
    prices: &dyn PriceSource,
    flow_yaml: &str,
    recording: Option<&str>,
    model: Option<&str>,
) -> AppResult<CostEstimate> {
    let mut not_priced = Vec::new();
    let (body, steps) = match recording {
        Some(text) => {
            let recording = Recording::parse(text).map_err(|error| AppError::Internal(error.to_string()))?;
            let calls = model_calls(&recording);
            let mut body = json!({"recording": sizes_only(&calls)});
            if let (Some(model), Some(map)) = (model, body.as_object_mut()) {
                map.insert("model".into(), json!(bare(model)));
            }
            let steps = calls
                .iter()
                .map(|call| (call.step(), model.map_or_else(|| call.model.clone(), |model| bare(model).to_owned())))
                .collect::<Vec<_>>();
            (body, steps)
        }
        None => {
            let (calls, skipped) = declared_calls(flow_yaml, model)?;
            not_priced = skipped;
            if calls.is_empty() {
                return Ok(CostEstimate {
                    from_recording: false,
                    total: Rupiah { low: 0, expected: 0, high: 0 },
                    steps: Vec::new(),
                    not_priced: not_priced.clone(),
                    no_model_steps: not_priced.is_empty(),
                });
            }
            let steps = calls.iter().map(|call| (call.node.clone(), call.model.clone())).collect::<Vec<_>>();
            (json!({"calls": calls.iter().map(|call| call.to_json()).collect::<Vec<_>>()}), steps)
        }
    };
    let answer = prices.post("estimate", &body).await?;
    if !answer.is_object() {
        return Err(not_understood());
    }
    Ok(CostEstimate {
        from_recording: answer.get("basis").and_then(Value::as_str) == Some("recording"),
        total: Rupiah::from_span(answer.get("total")),
        steps: step_costs(&answer, &steps)?,
        not_priced,
        no_model_steps: false,
    })
}
