use futures::future::BoxFuture;
use serde_json::{json, Value};
use std::sync::Mutex;

use super::declared::declared_calls;
use super::estimate::estimate;
use super::router::PriceSource;
use super::savings::{plan, read_advice, recommend_body, switches_for, try_models, Trial};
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
async fn the_estimate_of_a_document_sends_no_step_name_and_names_the_rows_by_position() {
    let answer = json!({
        "basis": "declared",
        "calls": [
            {"node": "call-1", "model": "gpt-5.4", "count": 1, "cost": span(20, 45, 120)},
            {"node": "call-2", "model": "claude-sonnet-5-5", "count": 4, "cost": span(5, 10, 30)},
        ],
        "total": span(25, 55, 150),
    });
    let stub = Stub::new(vec![answer]);
    let result = estimate(&stub, FLOW, None, None).await.unwrap();
    assert!(!result.from_recording);
    assert_eq!((result.total.low, result.total.expected, result.total.high), (25, 55, 150));
    let steps: Vec<(&str, u64)> = result.steps.iter().map(|step| (step.step.as_str(), step.calls)).collect();
    assert_eq!(steps, [("extract", 1), ("agent", 4)]);
    let asked = stub.asked.lock().unwrap();
    assert_eq!(asked[0].0, "estimate");
    let calls = asked[0].1["calls"].as_array().unwrap();
    assert_eq!(calls.len(), 2);
    assert!(calls.iter().all(|call| call.get("node").is_none()), "{calls:?}");
    assert!(!asked[0].1.to_string().contains("extract"));
}

/// A recording as Graphrt writes it, with a marker word in every field that holds text of the run.
const MARKED: &[&str] = &[
    r#"{"graphrt_recording":1,"created_by":"graphrt desktop MARKversion"}"#,
    r#"{"seq":1,"kind":"model","node":"MARKnode","target":"openai","input":{"model":"gpt-5.4","max_tokens":400,"temperature":0.2,"messages":[{"role":"system","content":[{"type":"text","text":"MARKsystem"}]},{"role":"user","content":[{"type":"text","text":"MARKuser"},{"type":"image_url","image_url":{"url":"https://MARKimage.test/a.png"}}]}],"tools":[{"name":"MARKtoolspec","description":"MARKtoolspec finds","parameters":{"type":"object"}}]},"output":{"deltas":[{"reasoning":"MARKreason"},{"provider_state":{"id":"MARKstate"}},{"text":"MARKanswer one"},{"tool_call":{"index":0,"id":"call_MARKid","name":"MARKtoolname","arguments":"{\"q\":\"MARKtool"}},{"tool_call":{"index":0,"arguments":"args\"}"}},{"usage":{"prompt_tokens":120,"completion_tokens":3,"total_tokens":123}},{"usage":{"prompt_tokens":100,"completion_tokens":8}},{"warning":"MARKwarning"},{"finish":"tool_calls"}]},"ms":900}"#,
    r#"{"seq":2,"kind":"tool","node":"MARKnode","target":"search/MARKtoolname","input":{"arguments":{"q":"MARKtoolargs"}},"output":{"text":"MARKtoolresult","is_error":false}}"#,
    r#"{"seq":3,"kind":"node","node":"MARKpluginstep","target":"http-request","input":{"type":"http-request","config":{"url":"https://MARKurl.test/orders"},"inputs":{}},"output":{"outputs":{"body":"MARKplugin"}}}"#,
    r#"{"seq":4,"kind":"embedding","target":"MARKembedder","input":{"model":"text-embedding-3-small","texts":["MARKembedded"]},"output":{"vectors":[[0.1]],"tokens":3}}"#,
    r#"{"seq":5,"kind":"model","target":"openai","input":{"model":"gpt-4o-mini","messages":[{"role":"user","content":"MARKsecond é日本","id":"MARKmsgid"}]},"output":{"deltas":[{"text":"MARKanswer two"}]}}"#,
];

fn marked() -> String {
    MARKED.join("\n")
}

fn two_rows() -> Value {
    json!({
        "basis": "recording",
        "calls": [
            {"node": "call-1", "model": "gpt-5.4", "count": 1, "cost": span(1, 2, 3)},
            {"node": "call-2", "model": "gpt-4o-mini", "count": 1, "cost": span(4, 5, 6)},
        ],
        "total": span(5, 7, 9),
    })
}

fn posted_recording_lines(body: &Value) -> Vec<Value> {
    body["recording"].as_str().unwrap().lines().map(|line| serde_json::from_str(line).unwrap()).collect()
}

#[tokio::test]
async fn the_estimate_of_a_recording_sends_no_word_of_the_run() {
    let stub = Stub::new(vec![two_rows()]);
    let result = estimate(&stub, FLOW, Some(&marked()), None).await.unwrap();
    assert!(result.from_recording);
    let asked = stub.asked.lock().unwrap();
    let body = asked[0].1.to_string();
    assert!(!body.contains("MARK"), "{body}");
    // The step names come from this side, by position.
    let steps: Vec<&str> = result.steps.iter().map(|step| step.step.as_str()).collect();
    assert_eq!(steps, ["MARKnode", "call-5"]);
}

#[tokio::test]
async fn the_plan_sends_no_word_of_the_run() {
    let answer = json!({"model_calls": 2, "run_cost": span(1, 2, 3), "budget_idr": 5000, "candidates": [], "test_cost": span(0, 0, 0)});
    let stub = Stub::new(vec![answer]);
    plan(&stub, "run-1", &marked(), 5000, 3).await.unwrap();
    let asked = stub.asked.lock().unwrap();
    let body = asked[0].1.to_string();
    assert!(!body.contains("MARK"), "{body}");
}

#[tokio::test]
async fn the_estimate_and_the_plan_send_the_same_lines_built_by_the_router_rules() {
    let answer = json!({"model_calls": 2, "run_cost": span(1, 2, 3), "budget_idr": 5000, "candidates": [], "test_cost": span(0, 0, 0)});
    let stub = Stub::new(vec![two_rows(), answer]);
    estimate(&stub, FLOW, Some(&marked()), None).await.unwrap();
    plan(&stub, "run-1", &marked(), 5000, 3).await.unwrap();
    let asked = stub.asked.lock().unwrap();
    assert_eq!(asked[0].1["recording"], asked[1].1["recording"]);
    let lines = posted_recording_lines(&asked[0].1);
    // The largest of each usage figure over the call (not the last piece), with its output limit.
    let with_usage = json!({"kind": "model", "input": {"model": "gpt-5.4", "max_tokens": 400},
        "output": {"deltas": [{"usage": {"prompt_tokens": 120, "completion_tokens": 8}}]}});
    // No usage and no output limit: a filler as long as the prompt, in characters and not bytes
    // ("MARKsecond é日本" is 14 characters and 19 bytes), without the values of role, type and id.
    let without_usage = json!({"kind": "model", "input": {"model": "gpt-4o-mini", "messages": "x".repeat(14)},
        "output": {"deltas": []}});
    assert_eq!(lines, [json!({"graphrt_recording": 1}), with_usage, without_usage]);
}

#[tokio::test]
async fn a_model_override_is_kept_as_the_top_level_field() {
    let stub = Stub::new(vec![two_rows()]);
    estimate(&stub, FLOW, Some(&marked()), Some("openai/gpt-4o-mini")).await.unwrap();
    let asked = stub.asked.lock().unwrap();
    assert_eq!(asked[0].1["model"], "gpt-4o-mini");
}

#[tokio::test]
async fn two_calls_of_one_step_stay_two_rows() {
    let line = r#"{"seq":1,"kind":"model","node":"extract","target":"openai","input":{"model":"gpt-5.4"},"output":{"deltas":[{"usage":{"prompt_tokens":10,"completion_tokens":2}}]}}"#;
    let recording = format!("{{\"graphrt_recording\":1}}\n{line}\n{}", line.replace("\"seq\":1", "\"seq\":2"));
    let stub = Stub::new(vec![two_rows()]);
    let result = estimate(&stub, FLOW, Some(&recording), None).await.unwrap();
    let steps: Vec<&str> = result.steps.iter().map(|step| step.step.as_str()).collect();
    assert_eq!(steps, ["extract", "extract"]);
    assert_eq!(posted_recording_lines(&stub.asked.lock().unwrap()[0].1).len(), 3);
}

#[tokio::test]
async fn an_answer_with_another_number_of_calls_is_an_error() {
    let mut answer = two_rows();
    answer["calls"].as_array_mut().unwrap().pop();
    let stub = Stub::new(vec![answer]);
    let refused = estimate(&stub, FLOW, Some(&marked()), None).await;
    assert!(matches!(refused, Err(crate::error::AppError::Model(_))), "{refused:?}");
}

#[tokio::test]
async fn a_recording_that_cannot_be_read_sends_nothing() {
    let stub = Stub::new(Vec::new());
    let refused = estimate(&stub, FLOW, Some("{\"graphrt_recording\":1}\nnot json MARKsecret"), None).await;
    assert!(refused.is_err());
    let refused = plan(&stub, "run-1", "not a recording", 5000, 3).await;
    assert!(refused.is_err());
    assert!(stub.asked.lock().unwrap().is_empty());
}

fn recording_of(lines: &[&str]) -> graphrt_record::Recording {
    let text =
        std::iter::once(r#"{"graphrt_recording":1}"#).chain(lines.iter().copied()).collect::<Vec<_>>().join("\n");
    graphrt_record::Recording::parse(&text).unwrap()
}

#[test]
fn the_comparison_sends_the_answers_tools_and_step_names_and_nothing_else() {
    let original = graphrt_record::Recording::parse(&marked()).unwrap();
    let body = recommend_body(&original, &[("gpt-4o-mini".to_owned(), original.clone())], &[]);
    let text = body.to_string();
    for sent in ["MARKanswer one", "MARKanswer two", "MARKtoolname", "MARKtoolargs", "MARKnode"] {
        assert!(text.contains(sent), "{sent} is compared: {text}");
    }
    for kept in [
        "MARKsystem",
        "MARKuser",
        "MARKimage",
        "MARKtoolspec",
        "MARKreason",
        "MARKstate",
        "MARKid",
        "MARKwarning",
        "MARKtoolresult",
        "MARKpluginstep",
        "MARKplugin",
        "MARKurl",
        "MARKembed",
        "MARKsecond",
        "MARKmsgid",
        "MARKversion",
    ] {
        assert!(!text.contains(kept), "{kept} must not be sent: {text}");
    }
    assert!(body.get("judge").is_none());
    // A call without usage carries its output limit and a filler, so the router prices it as before.
    let original_lines: Vec<Value> =
        body["original"].as_str().unwrap().lines().map(|line| serde_json::from_str(line).unwrap()).collect();
    assert_eq!(original_lines[2]["seq"], 5);
    assert_eq!(original_lines[2]["input"]["messages"], "x".repeat(14));
    assert_eq!(
        original_lines[1]["output"]["deltas"][1],
        json!({"tool_call": {"index": 0, "name": "MARKtoolname", "arguments": "{\"q\":\"MARKtoolargs\"}"}})
    );
}

#[test]
fn a_candidate_sends_only_its_own_model_calls_also_a_step_that_already_used_it() {
    let first = r#"{"seq":1,"kind":"model","node":"a","target":"openai","input":{"model":"gpt-5.4"},"output":{"deltas":[{"text":"long answer"},{"usage":{"prompt_tokens":10,"completion_tokens":2}}]}}"#;
    let second = r#"{"seq":2,"kind":"model","node":"b","target":"openai","input":{"model":"gpt-4o-mini"},"output":{"deltas":[{"text":"served from the recording"}]}}"#;
    let new = r#"{"seq":3,"kind":"model","node":"a","target":"openai","input":{"model":"gpt-4o-mini"},"output":{"deltas":[{"text":"short answer"},{"usage":{"prompt_tokens":10,"completion_tokens":1}}]}}"#;
    let original = recording_of(&[first, second]);
    let candidate = recording_of(&[first, second, new]);
    let body = recommend_body(&original, &[("openai/gpt-4o-mini".to_owned(), candidate)], &[]);
    let lines: Vec<Value> = body["candidates"][0]["recording"]
        .as_str()
        .unwrap()
        .lines()
        .skip(1)
        .map(|line| serde_json::from_str(line).unwrap())
        .collect();
    let calls: Vec<(&str, &str)> =
        lines.iter().map(|line| (line["node"].as_str().unwrap(), line["input"]["model"].as_str().unwrap())).collect();
    assert_eq!(calls, [("b", "gpt-4o-mini"), ("a", "gpt-4o-mini")]);
    assert!(!body.to_string().contains("long answer\"}],\"model\""), "the original call of a is in the original only");
    assert!(lines
        .iter()
        .all(|line| line["input"].get("max_tokens").is_none() && line["input"].get("messages").is_none()));
}

#[test]
fn a_saved_secret_split_over_two_streamed_pieces_is_not_sent() {
    let secret = "sk-live-0123456789abcdef";
    let line = r#"{"seq":1,"kind":"model","node":"a","target":"openai","input":{"model":"gpt-5.4"},"output":{"deltas":[{"text":"the key is sk-live-01234"},{"text":"56789abcdef, keep it"},{"tool_call":{"index":0,"name":"send","arguments":"{\"key\":\"sk-live-0123"}},{"tool_call":{"index":0,"arguments":"456789abcdef\"}"}}]}}"#;
    let original = recording_of(&[line]);
    let body = recommend_body(&original, &[], &[secret.to_owned()]).to_string();
    assert!(!body.contains(secret), "{body}");
    assert!(body.contains("keep it"));
}

#[tokio::test]
async fn trying_cheaper_models_without_consent_posts_nothing_and_runs_nothing() {
    use std::sync::Arc;
    #[derive(Debug)]
    struct NoSink;
    impl crate::engine::RunEventSink for NoSink {
        fn send(&self, _payload: crate::engine::RunEventPayload) {}
    }
    let dir = tempfile::tempdir().unwrap();
    let db = Arc::new(crate::storage::Database::open_in_memory().unwrap());
    let credentials = Arc::new(crate::credentials::CredentialStore::in_memory());
    let runs = crate::engine::RunManager::new(db.clone(), credentials, Arc::new(NoSink));
    let store = crate::recordings::RecordingStore::new(dir.path());
    std::fs::create_dir_all(dir.path().join("recordings")).unwrap();
    std::fs::write(store.file_for("run-1").unwrap(), marked()).unwrap();
    let agent = db
        .create_agent(crate::storage::models::NewAgent {
            name: "support".into(),
            kind: crate::storage::models::AgentKind::Task,
            description: "test".into(),
            flow_yaml: FLOW.into(),
        })
        .unwrap();
    let stub = Stub::new(Vec::new());
    let trial = Trial {
        prices: &stub,
        runs: &runs,
        store: &store,
        agent: &agent,
        flow_yaml: FLOW,
        run_id: "run-1",
        inputs: json!({"q": "where is my order"}),
        files_chosen: false,
        secrets: Vec::new(),
        as_person: true,
        recorded_failures: None,
    };
    let refused = try_models(trial, &["gpt-4o-mini".to_owned()], false).await;
    assert!(matches!(refused, Err(crate::error::AppError::InvalidInput(_))), "{refused:?}");
    assert!(stub.asked.lock().unwrap().is_empty());
    assert!(db.list_runs_started_since("1970-01-01T00:00:00Z", Some(&agent.id)).unwrap().is_empty());
}

#[test]
fn a_saved_secret_written_escaped_in_json_is_not_sent() {
    let secret = "pa\"ss\\word-123";
    let line = r#"{"seq":1,"kind":"model","node":"a","target":"openai","input":{"model":"gpt-5.4"},"output":{"deltas":[{"tool_call":{"index":0,"name":"login","arguments":"{\"value\":\"pa\\\"ss\\\\word-123\"}"}},{"text":"done"}]}}"#;
    let original = recording_of(&[line]);
    let body = recommend_body(&original, &[], &[secret.to_owned()]).to_string();
    assert!(!body.contains("word-123"), "{body}");
}

#[test]
fn two_different_answers_that_were_both_cut_do_not_look_the_same_to_the_router() {
    let answer = |token: &str| {
        format!(
            r#"{{"seq":1,"kind":"model","node":"a","target":"openai","input":{{"model":"gpt-5.4"}},"output":{{"deltas":[{{"text":"Token: {token}\nThanks"}}]}}}}"#
        )
    };
    let original = recording_of(&[&answer("111")]);
    let candidate = recording_of(&[&answer("222").replace("gpt-5.4", "gpt-4o-mini")]);
    let body = recommend_body(&original, &[("gpt-4o-mini".to_owned(), candidate)], &[]);
    let text_of = |recording: &Value| -> String {
        let line: Value = serde_json::from_str(recording.as_str().unwrap().lines().nth(1).unwrap()).unwrap();
        line["output"]["deltas"][0]["text"].as_str().unwrap().to_owned()
    };
    let (original_text, candidate_text) = (text_of(&body["original"]), text_of(&body["candidates"][0]["recording"]));
    assert!(!original_text.contains("111") && !candidate_text.contains("222"), "{original_text} / {candidate_text}");
    assert_ne!(original_text, candidate_text);
}

#[test]
fn the_masks_hold_rare_numbers_so_a_numbered_list_still_differs() {
    let answer = |token: &str| {
        format!(
            r#"{{"seq":1,"kind":"model","node":"a","target":"openai","input":{{"model":"gpt-5.4"}},"output":{{"deltas":[{{"text":"Token: {token}\n1. Open the meter\n2. Type the token\n3. Done"}}]}}}}"#
        )
    };
    let original = recording_of(&[&answer("111")]);
    let candidate = recording_of(&[&answer("222").replace("gpt-5.4", "gpt-4o-mini")]);
    let body = recommend_body(&original, &[("gpt-4o-mini".to_owned(), candidate)], &[]).to_string();
    assert!(body.contains("[redacted 7100001]") && body.contains("[redacted 7100002]"), "{body}");
    assert!(!body.contains("[redacted 1]") && !body.contains("[redacted 2]"), "{body}");
}

/// A whole test of cheaper models against fake servers: a scripted model stands in for the provider and the stub
/// for the router. Returns the posted bodies and how many model calls were made.
async fn tried(consent: bool) -> (AppResult<super::savings::SavingsAdvice>, Vec<(String, Value)>, usize) {
    use graphrt_llm::mock::MockModel;
    use graphrt_llm::{ChatModel, ModelRegistry};
    use std::sync::Arc;
    #[derive(Debug)]
    struct NoSink;
    impl crate::engine::RunEventSink for NoSink {
        fn send(&self, _payload: crate::engine::RunEventPayload) {}
    }
    #[derive(Debug)]
    struct FixedModel(Arc<dyn ChatModel>);
    impl crate::engine::ModelRegistrySource for FixedModel {
        fn build_registry(
            &self,
            _credentials: &crate::credentials::CredentialStore,
            _db: &crate::storage::Database,
        ) -> AppResult<ModelRegistry> {
            Ok(ModelRegistry::new().with("openai", self.0.clone()))
        }
    }
    const SECRET: &str = "SAVEDSECRET-0123456789";
    let flow = include_str!("../../fixtures/flows/simple_answer.yaml")
        .replace("name: gpt-4o-mini", "name: gpt-5.4")
        .replace("You answer clearly in at most three sentences.", "MARKprompt answer the customer.");
    let recording = [
        r#"{"graphrt_recording":1,"created_by":"graphrt desktop test"}"#.to_owned(),
        r#"{"seq":1,"kind":"tool","node":"answer_question","target":"orders/search","input":{"arguments":{"q":"order 7"}},"output":{"text":"MARKtoolresult order 7 ships today","is_error":false}}"#.to_owned(),
        serde_json::json!({"seq": 2, "kind": "model", "node": "answer_question", "target": "openai",
            "input": {"model": "gpt-5.4", "max_tokens": 400, "messages": [
                {"role": "system", "content": [{"type": "text", "text": "MARKprompt answer the customer."}]},
                {"role": "user", "content": [{"type": "text", "text": "Where is order 7?"}]}]},
            "output": {"deltas": [{"text": "It ships today."}, {"usage": {"prompt_tokens": 40, "completion_tokens": 5}}]}})
        .to_string(),
    ]
    .join("\n");
    let dir = tempfile::tempdir().unwrap();
    let db = Arc::new(crate::storage::Database::open_in_memory().unwrap());
    let credentials = Arc::new(crate::credentials::CredentialStore::in_memory());
    credentials.set_api_key(crate::credentials::ModelProvider::Openai, "sk-test-not-real").unwrap();
    // The saved secret comes in two streamed pieces: the recorder cannot see it, the second removal must.
    let mut answer = MockModel::text("It ships today. Use SAVEDSECRET-01234");
    answer.insert(1, graphrt_llm::ChatDelta::Text("56789 to track it.".to_owned()));
    let model = Arc::new(MockModel::new(vec![answer]));
    let runs = crate::engine::RunManager::new(db.clone(), credentials, Arc::new(NoSink))
        .with_model_registry_source(Arc::new(FixedModel(model.clone())));
    let store = crate::recordings::RecordingStore::new(dir.path());
    std::fs::create_dir_all(dir.path().join("recordings")).unwrap();
    // A recording ends every line with a newline: the test appends its new calls after it.
    std::fs::write(store.file_for("run-1").unwrap(), format!("{recording}\n")).unwrap();
    let agent = db
        .create_agent(crate::storage::models::NewAgent {
            name: "orders".into(),
            kind: crate::storage::models::AgentKind::Task,
            description: "test".into(),
            flow_yaml: flow.clone(),
        })
        .unwrap();
    let stub = Stub::new(vec![advice_answer()]);
    let trial = Trial {
        prices: &stub,
        runs: &runs,
        store: &store,
        agent: &agent,
        flow_yaml: &flow,
        run_id: "run-1",
        inputs: json!({"question": "Where is order 7?"}),
        files_chosen: false,
        secrets: vec![SECRET.to_owned()],
        as_person: true,
        recorded_failures: None,
    };
    let result = try_models(trial, &["gpt-4o-mini".to_owned()], consent).await;
    let asked = stub.asked.lock().unwrap().clone();
    (result, asked, model.requests().len())
}

#[tokio::test]
async fn a_test_of_cheaper_models_posts_no_prompt_tool_result_or_saved_secret() {
    let (result, asked, model_calls) = tried(true).await;
    result.unwrap();
    assert!(model_calls >= 1, "the candidate was called");
    assert_eq!(asked.len(), 1);
    assert_eq!(asked[0].0, "savings/recommend");
    let body = asked[0].1.to_string();
    for kept in ["MARKprompt", "MARKtoolresult", "Where is order 7", "SAVEDSECRET-0123456789"] {
        assert!(!body.contains(kept), "{kept} must not be sent: {body}");
    }
    assert!(body.contains("It ships today."), "the answers are compared: {body}");
}

#[tokio::test]
async fn without_consent_the_same_test_calls_no_model_and_posts_nothing() {
    let (result, asked, model_calls) = tried(false).await;
    assert!(matches!(result, Err(crate::error::AppError::InvalidInput(_))), "{result:?}");
    assert_eq!((asked.len(), model_calls), (0, 0));
}

#[test]
fn the_test_runs_without_backup_models_and_without_memory_writes() {
    let flow = r#"version: "1"
name: support
graph:
  nodes:
    - { id: start, type: start, variables: [{ variable: question, type: paragraph, required: true }] }
    - id: helper
      type: agent
      model: { provider: openai, name: gpt-5.4, fallbacks: [{ provider: anthropic, name: claude-haiku-5-5 }] }
      query: "{{#start.question#}}"
      long_term_memory: { graph: true }
    - { id: end, type: end, outputs: [{ variable: result, value_selector: [helper, text], value_type: string }] }
  edges:
    - { source: start, target: helper }
    - { source: helper, target: end }
"#;
    let switches = [crate::agent_graph::node_models::ModelSwitch {
        node_id: "helper".into(),
        provider: "openai".into(),
        model: "gpt-4o-mini".into(),
    }];
    let trial = super::savings::trial_flow(flow, &switches).unwrap();
    assert!(!trial.contains("fallbacks") && !trial.contains("anthropic"), "{trial}");
    assert!(trial.contains("gpt-4o-mini"));
    let workflow = graphrt_core::Workflow::parse(&trial).unwrap();
    let step = workflow.graph.nodes.iter().find(|node| node.id == "helper").unwrap();
    assert_eq!(step.config.get("long_term_memory"), Some(&json!({"graph": true, "write": "off"})), "{trial}");
}

/// Graphrt Studio reads a missing argument as `null`: a page without `consent` is refused before the command runs.
#[cfg(all(feature = "studio", not(feature = "desktop")))]
#[tokio::test]
async fn studio_refuses_a_test_without_the_consent_argument() {
    use crate::host::rpc::{ChannelHub, RpcContext, StateRegistry};
    use crate::host::ChannelSink;
    use std::sync::Arc;
    struct NoChannels;
    impl ChannelHub for NoChannels {
        fn open(&self, _id: &str) -> ChannelSink {
            Arc::new(|_value| Ok(()))
        }
    }
    let context = RpcContext::new(Arc::new(StateRegistry::new()), Arc::new(NoChannels));
    let refused = crate::commands::cost::try_cheaper_models::rpc(context, json!({"runId": "run-1", "models": ["m"]}))
        .await
        .unwrap_err();
    assert_eq!(refused.status, 400);
    assert!(refused.body["message"].as_str().unwrap().contains("consent"), "{:?}", refused.body);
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

/// The failed steps of a recorded run are read from its stored events, with the frame of the loop
/// item they failed in.
#[test]
fn the_failures_of_a_recorded_run_are_read_with_their_frame_from_its_events() {
    let db = crate::storage::Database::open_in_memory().unwrap();
    let agent = db
        .create_agent(crate::storage::models::NewAgent {
            name: "offers".into(),
            kind: crate::storage::models::AgentKind::Task,
            description: "test".into(),
            flow_yaml: FLOW.into(),
        })
        .unwrap();
    let run = db.insert_run(&agent.id, 1, crate::storage::models::RunTrigger::Manual).unwrap();
    db.append_run_event(&run.id, &json!({"type": "run_started", "run_id": run.id, "resumed": false})).unwrap();
    let failed = graphrt_core::event::Event::NodeFailed {
        frame: std::sync::Arc::from("each[1]"),
        node_id: std::sync::Arc::from("check"),
        exec_id: std::sync::Arc::from("x1"),
        error: "text check failed with 1 issue(s): no bad offers".into(),
        error_type: "text_check".into(),
        handled: true,
        outputs: Default::default(),
        elapsed_ms: 3,
    };
    db.append_run_event(&run.id, &serde_json::to_value(&failed).unwrap()).unwrap();

    let read = super::savings::recorded_failures(&db, &run.id);

    assert_eq!(read, Some(vec![("each[1]".to_owned(), "check".to_owned())]));
    assert_eq!(super::savings::recorded_failures(&db, "no-such-run"), None);
}
