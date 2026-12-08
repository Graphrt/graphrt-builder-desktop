use futures::future::BoxFuture;
use serde_json::{json, Value};
use std::sync::Mutex;

use super::declared::declared_calls;
use super::estimate::estimate;
use super::router::PriceSource;
use super::savings::{plan, read_advice, switches_for};
use crate::error::AppResult;

/// Answers every call with the next canned answer and keeps what was asked.
struct Stub {
    answers: Mutex<Vec<Value>>,
    asked: Mutex<Vec<(String, Value)>>,
}

impl Stub {
    fn new(answers: Vec<Value>) -> Self {
        Self { answers: Mutex::new(answers), asked: Mutex::new(Vec::new()) }
    }
}

impl PriceSource for Stub {
    fn post<'a>(&'a self, path: &'a str, body: &'a Value) -> BoxFuture<'a, AppResult<Value>> {
        Box::pin(async move {
            self.asked.lock().unwrap().push((path.to_owned(), body.clone()));
            Ok(self.answers.lock().unwrap().remove(0))
        })
    }
}

fn money(idr: u64) -> Value {
    json!({"idr": idr, "usd_micro": idr * 60})
}

fn span(low: u64, expected: u64, high: u64) -> Value {
    json!({"low": money(low), "expected": money(expected), "high": money(high)})
}

const FLOW: &str = r#"version: "1"
name: support
graph:
  nodes:
    - { id: start, type: start, variables: [ { variable: q, type: paragraph, required: true } ] }
    - id: extract
      type: llm
      model: { provider: openai, name: gpt-5.4, completion_params: { max_tokens: 200 } }
      prompt_template:
        - { role: system, text: "Extract the order id." }
        - { role: user, text: "{{#start.q#}}" }
    - id: agent
      type: agent
      model: { provider: anthropic, name: claude-sonnet-5-5 }
      instruction: "You are an order desk assistant."
      query: "{{#start.q#}}"
      max_iterations: 4
    - { id: answer, type: answer, answer: "{{#agent.text#}}" }
  edges:
    - { source: start, target: extract }
    - { source: extract, target: agent }
    - { source: agent, target: answer }
"#;

#[test]
fn the_declared_calls_carry_the_limits_of_each_step() {
    let (calls, skipped) = declared_calls(FLOW, None).unwrap();
    assert!(skipped.is_empty());
    assert_eq!(calls.len(), 2);
    assert_eq!(
        (calls[0].node.as_str(), calls[0].model.as_str(), calls[0].max_output_tokens, calls[0].count),
        ("extract", "gpt-5.4", Some(200), 1)
    );
    assert_eq!((calls[1].model.as_str(), calls[1].count), ("claude-sonnet-5-5", 4));
}

#[test]
fn a_model_override_prices_every_step_as_that_model_and_drops_the_provider() {
    let (calls, _) = declared_calls(FLOW, Some("openai/gpt-4o-mini")).unwrap();
    assert!(calls.iter().all(|call| call.model == "gpt-4o-mini"));
}

#[test]
fn a_step_whose_model_is_a_variable_is_listed_not_priced() {
    let flow = FLOW.replace("name: gpt-5.4", "name: \"{{#start.q#}}\"");
    let (calls, skipped) = declared_calls(&flow, None).unwrap();
    assert_eq!(skipped, ["extract"]);
    assert_eq!(calls.len(), 1);
}

#[tokio::test]
async fn the_estimate_of_a_document_asks_the_router_for_each_model_step() {
    let answer = json!({
        "basis": "declared",
        "calls": [{"node": "extract", "model": "gpt-5.4", "count": 1, "cost": span(20, 45, 120)}],
        "total": span(20, 45, 120),
    });
    let stub = Stub::new(vec![answer]);
    let result = estimate(&stub, FLOW, None, None).await.unwrap();
    assert!(!result.from_recording);
    assert_eq!((result.total.low, result.total.expected, result.total.high), (20, 45, 120));
    assert_eq!(result.steps[0].step, "extract");
    let asked = stub.asked.lock().unwrap();
    assert_eq!(asked[0].0, "estimate");
    assert_eq!(asked[0].1["calls"].as_array().unwrap().len(), 2);
}

#[tokio::test]
async fn the_estimate_of_a_recording_sends_the_recording_and_says_so() {
    let stub = Stub::new(vec![json!({"basis": "recording", "calls": [], "total": span(1, 2, 3)})]);
    let result = estimate(&stub, FLOW, Some("{\"graphrt_recording\":1}"), Some("openai/gpt-4o-mini")).await.unwrap();
    assert!(result.from_recording);
    let asked = stub.asked.lock().unwrap();
    assert_eq!(asked[0].1["recording"], "{\"graphrt_recording\":1}");
    assert_eq!(asked[0].1["model"], "gpt-4o-mini");
}

#[tokio::test]
async fn an_agent_without_model_steps_costs_nothing_and_asks_nobody() {
    let flow = r#"version: "1"
name: plain
graph:
  nodes:
    - { id: start, type: start, variables: [] }
    - { id: answer, type: answer, answer: "hi" }
  edges:
    - { source: start, target: answer }
"#;
    let stub = Stub::new(Vec::new());
    let result = estimate(&stub, flow, None, None).await.unwrap();
    assert!(result.no_model_steps);
    assert_eq!(result.total.expected, 0);
    assert!(stub.asked.lock().unwrap().is_empty());
}

const RECORDING: &str = concat!(
    "{\"graphrt_recording\":1}\n",
    "{\"seq\":1,\"kind\":\"model\",\"node\":\"extract\",\"target\":\"openai\",\"input\":{\"model\":\"gpt-5.4\"},\"output\":{\"deltas\":[]}}\n"
);

#[tokio::test]
async fn the_plan_lists_the_candidates_and_what_the_test_costs_before_anything_runs() {
    let answer = json!({
        "model_calls": 1, "run_cost": span(30, 60, 150), "budget_idr": 5000,
        "candidates": [
            {"model": "cheap-model", "calls": 1, "test_cost": span(1, 2, 5), "saving_per_run_if_equivalent": money(50), "selected": true},
            {"model": "pricey", "calls": 1, "test_cost": span(900, 2000, 9000), "saving_per_run_if_equivalent": money(5), "selected": false, "skipped": "over the limit"},
        ],
        "test_cost": span(1, 2, 5),
    });
    let stub = Stub::new(vec![answer]);
    let result = plan(&stub, "run-1", RECORDING, 300, 2).await.unwrap();
    assert_eq!(result.provider, "openai");
    assert_eq!(result.limit, 5000);
    assert_eq!(result.test_cost.high, 5);
    assert!(result.candidates[0].selected && result.candidates[0].skipped.is_none());
    assert_eq!(result.candidates[1].skipped.as_deref(), Some("over the limit"));
    let asked = stub.asked.lock().unwrap();
    assert_eq!(
        (asked[0].0.as_str(), asked[0].1["max_test_cost_idr"].clone(), asked[0].1["max_candidates"].clone()),
        ("savings/plan", json!(300), json!(2))
    );
}

#[tokio::test]
async fn a_recording_without_a_model_call_has_nothing_to_make_cheaper() {
    let stub = Stub::new(Vec::new());
    let refused = plan(&stub, "run-1", "{\"graphrt_recording\":1}\n", 5000, 3).await;
    assert!(refused.is_err());
    assert!(stub.asked.lock().unwrap().is_empty());
}

fn advice_answer() -> Value {
    json!({
        "nodes": [
            {"node": "extract", "original_model": "gpt-5.4", "action": "switch",
             "summary": "move node extract from gpt-5.4 to cheap-model: saves Rp 50 per run, same quality on the recorded run",
             "saving_per_run": money(50),
             "results": [{"model": "cheap-model", "verdict": "equivalent", "reasons": []}],
             "apply": {"node_model": "cheap-model", "routing_rule": {"hint": "extract", "tier": "lite"}}},
            {"node": "agent", "original_model": "claude-sonnet-5-5", "action": "keep",
             "summary": "keep node agent on claude-sonnet-5-5: the answers could not be proven the same",
             "saving_per_run": money(0), "results": []},
        ],
        "saving_per_run": money(50),
    })
}

#[test]
fn the_advice_says_which_steps_to_move_and_which_to_keep() {
    let advice = read_advice("run-1", "openai", vec!["cheap-model".into()], Vec::new(), &advice_answer());
    assert_eq!(advice.saves_per_run, 50);
    assert!(advice.steps[0].switch && advice.steps[0].to_model.as_deref() == Some("cheap-model"));
    assert!(!advice.steps[1].switch && advice.steps[1].to_model.is_none());
}

#[test]
fn only_a_step_the_advice_says_to_switch_can_be_applied_and_it_keeps_the_tested_provider() {
    let advice = read_advice("run-1", "openai", vec!["cheap-model".into()], Vec::new(), &advice_answer());
    let switches = switches_for(&advice, &["extract".to_owned()]).unwrap();
    assert_eq!((switches[0].provider.as_str(), switches[0].model.as_str()), ("openai", "cheap-model"));
    assert!(switches_for(&advice, &["agent".to_owned()]).is_err());
    assert!(switches_for(&advice, &["ghost".to_owned()]).is_err());
}
