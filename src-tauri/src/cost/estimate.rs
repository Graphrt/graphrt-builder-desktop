//! `graphrt estimate`: what a run costs, before it runs.

use serde::Serialize;
use serde_json::{json, Value};

use super::declared::{bare, declared_calls};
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

fn step_costs(answer: &Value) -> Vec<StepCost> {
    answer
        .get("calls")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .map(|call| StepCost {
            step: call.get("node").and_then(Value::as_str).unwrap_or_default().to_owned(),
            model: call.get("model").and_then(Value::as_str).unwrap_or_default().to_owned(),
            calls: call.get("count").and_then(Value::as_u64).unwrap_or(1),
            cost: Rupiah::from_span(call.get("cost")),
        })
        .collect()
}

/// Estimates one run of `flow_yaml`. With `recording` (the text of an earlier run's recording) the
/// figure comes from its tokens; `model` prices every call as if that model made it.
///
/// # Errors
/// `Workflow` for a document that cannot be read, `Model` when the router cannot answer.
pub async fn estimate(
    prices: &dyn PriceSource,
    flow_yaml: &str,
    recording: Option<&str>,
    model: Option<&str>,
) -> AppResult<CostEstimate> {
    let mut not_priced = Vec::new();
    let body = match recording {
        Some(text) => {
            let mut body = json!({"recording": text});
            if let (Some(model), Some(map)) = (model, body.as_object_mut()) {
                map.insert("model".into(), json!(bare(model)));
            }
            body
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
            json!({"calls": calls.iter().map(|call| call.to_json()).collect::<Vec<_>>()})
        }
    };
    let answer = prices.post("estimate", &body).await?;
    if !answer.is_object() {
        return Err(AppError::Model("the Graphrt router answered an estimate this app does not understand".into()));
    }
    Ok(CostEstimate {
        from_recording: answer.get("basis").and_then(Value::as_str) == Some("recording"),
        total: Rupiah::from_span(answer.get("total")),
        steps: step_costs(&answer),
        not_priced,
        no_model_steps: false,
    })
}
