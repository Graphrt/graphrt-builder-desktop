//! Runs against fake OpenAI and Anthropic servers that behave like the real ones: `404 model_not_found` for the
//! models the list says are closed on the server's day, and `400` for what the vendors' pages say a model refuses
//! (`model_rules::fake_openai_refusal`, `fake_anthropic_refusal`, written from those pages and not from the app's
//! own rules). No real model is called and no key is read.

use std::sync::Arc;

use chrono::NaiveDate;
use graphrt_llm::openai::{OpenAiConfig, OpenAiModel};
use serde_json::{json, Value as Json};

use super::*;
use crate::conversations::channels::fake_http::{FakeRequest, FakeResponse, FakeServer};

fn day(text: &str) -> NaiveDate {
    NaiveDate::parse_from_str(text, "%Y-%m-%d").expect("a date")
}

fn before_the_day() -> NaiveDate {
    day("2027-01-13")
}

fn on_the_day() -> NaiveDate {
    day("2027-01-14")
}

/// The fake's answer: what OpenAI's Chat Completions answer on `today`.
fn openai_on(today: NaiveDate, request: &FakeRequest) -> FakeResponse {
    let body = request.json();
    let model = body["model"].as_str().unwrap_or_default().to_owned();
    let closed = crate::model_lifecycle::closing("openai", &model, today).is_some_and(|closing| closing.closed);
    if closed || model == "gpt-made-up" {
        return FakeResponse::json(
            404,
            &json!({"error": {
                "message": format!("The model `{model}` does not exist or you do not have access to it."),
                "type": "invalid_request_error", "param": null, "code": "model_not_found"
            }}),
        );
    }
    let tools = body["tools"].as_array().cloned().unwrap_or_default();
    if let Some(problem) = crate::model_rules::fake_openai_refusal(&body) {
        return FakeResponse::json(400, &json!({"error": {"message": problem, "type": "invalid_request_error"}}));
    }
    let delta = match tools.first() {
        // The extractor asks through one tool: answer with a call of it.
        Some(tool) => json!({"role": "assistant", "tool_calls": [{
            "index": 0, "id": "call_1", "type": "function",
            "function": {"name": tool["function"]["name"], "arguments": "{\"city\":\"Bandung\"}"}
        }]}),
        // Plain text, which an extractor reading text also takes.
        None => json!({"role": "assistant", "content": "{\"city\": \"Bandung\"}"}),
    };
    let finish = if tools.is_empty() { "stop" } else { "tool_calls" };
    let first = json!({"id": "c1", "object": "chat.completion.chunk", "model": model, "choices": [{"index": 0, "delta": delta, "finish_reason": null}]});
    let last = json!({"id": "c1", "object": "chat.completion.chunk", "model": model,
        "choices": [{"index": 0, "delta": {}, "finish_reason": finish}],
        "usage": {"prompt_tokens": 10, "completion_tokens": 5, "total_tokens": 15}});
    FakeResponse::bytes(
        200,
        "text/event-stream",
        format!("data: {first}\n\ndata: {last}\n\ndata: [DONE]\n\n").into_bytes(),
    )
}

async fn fake_openai(today: NaiveDate) -> FakeServer {
    FakeServer::start(move |request| openai_on(today, request)).await
}

fn openai_model(server: &FakeServer) -> Arc<dyn ChatModel> {
    Arc::new(OpenAiModel::new(OpenAiConfig::new(server.base_url.clone(), Some("sk-fake".into()))).expect("client"))
}

fn harness_on(server: &FakeServer, today: fn() -> NaiveDate) -> Harness {
    let harness = harness_with_model(openai_model(server));
    Harness { runs: harness.runs.with_today(today), ..harness }
}

fn answer_flow(model: &str) -> String {
    format!(
        r#"version: "1"
name: answer
graph:
  nodes:
    - {{ id: start, type: start, variables: [ {{ variable: question, type: paragraph, required: true }} ] }}
    - id: write
      type: llm
      title: Write the answer
      model: {{ provider: openai, name: {model}, completion_params: {{ max_tokens: 100 }} }}
      prompt_template:
        - {{ role: user, text: "{{{{#start.question#}}}}" }}
    - {{ id: end, type: end, outputs: [ {{ variable: answer, value_selector: [write, text] }} ] }}
  edges:
    - {{ source: start, target: write }}
    - {{ source: write, target: end }}
"#
    )
}

fn models_asked(server: &FakeServer) -> Vec<String> {
    server
        .requests_to("/chat/completions")
        .iter()
        .map(|request| request.json()["model"].as_str().unwrap_or_default().to_owned())
        .collect()
}

fn failed_events(db: &Database, run_id: &str) -> Vec<Json> {
    db.list_run_events(run_id)
        .unwrap()
        .into_iter()
        .map(|event| event.event)
        .filter(|event| event["type"] == "node_failed" || event["type"] == "run_failed")
        .collect()
}

#[tokio::test]
async fn a_step_on_a_closed_model_says_which_model_and_what_to_switch_to() {
    let server = fake_openai(on_the_day()).await;
    let harness = harness_on(&server, on_the_day);
    let agent = create_agent(&harness.db, &answer_flow("gpt-4o-mini"));

    let run = harness.runs.start_run(&agent.id, RunTrigger::Manual, json!({"question": "Hi?"})).await.unwrap();
    wait_for_status(&harness.sink, &run.id, RunStatus::Failed).await;

    let failed = failed_events(&harness.db, &run.id);
    assert_eq!(failed.len(), 2, "{failed:?}");
    for event in &failed {
        assert_eq!(event["error_type"], "model_closed", "{event}");
        // The provider's words alone, for the original message: OpenAI answered 404, which is no "bad request".
        assert_eq!(
            event["closed_model"],
            json!({"provider": "openai", "model": "gpt-4o-mini", "closes": "2027-01-14", "replacement": "gpt-5.4-mini",
                "providerMessage": "The model `gpt-4o-mini` does not exist or you do not have access to it."})
        );
        let error = event["error"].as_str().unwrap();
        assert!(error.starts_with("OpenAI shut down the model gpt-4o-mini on 14 January 2027"), "{error}");
        assert!(error.contains("switch its steps to gpt-5.4-mini"), "{error}");
        assert!(
            error.ends_with("OpenAI said: The model `gpt-4o-mini` does not exist or you do not have access to it."),
            "the provider's words stay, without graphrt's label: {error}"
        );
        assert!(!error.contains("bad request"), "{error}");
    }
    let stored = harness.db.get_run(&run.id).unwrap();
    assert_eq!(stored.error_type.as_deref(), Some("model_closed"));
    let summary = crate::run_summary::get_run_summary(&harness.db, &run.id).unwrap();
    assert_eq!(summary.closed_model.unwrap()["replacement"], "gpt-5.4-mini", "the run's result says what to switch to");
    assert!(stored.error_message.unwrap().contains("gpt-5.4-mini"));
    // The person did nothing: the agent is as it was.
    assert_eq!(harness.db.get_agent(&agent.id).unwrap().flow_yaml, agent.flow_yaml);
    assert_eq!(models_asked(&server), ["gpt-4o-mini"]);
}

#[tokio::test]
async fn the_provider_words_alone_never_make_a_model_closed() {
    // OpenAI answers 404 for a model the list says closes tomorrow, and for one the list does not know: the app
    // keeps graphrt's own kind, the list decides, not the text.
    let server = fake_openai(on_the_day()).await;
    let harness = harness_on(&server, before_the_day);
    for model in ["gpt-4o-mini", "gpt-made-up"] {
        let agent = create_agent(&harness.db, &answer_flow(model));
        let run = harness.runs.start_run(&agent.id, RunTrigger::Manual, json!({"question": "Hi?"})).await.unwrap();
        wait_for_status(&harness.sink, &run.id, RunStatus::Failed).await;
        for event in failed_events(&harness.db, &run.id) {
            assert_eq!(event["error_type"], "model_bad_request", "{model}: {event}");
            assert!(event.get("closed_model").is_none());
        }
    }
}

#[tokio::test]
async fn after_the_one_click_change_the_run_and_the_schedule_use_the_replacement() {
    let server = fake_openai(on_the_day()).await;
    let harness = harness_on(&server, on_the_day);
    let agent = create_agent(&harness.db, &answer_flow("gpt-4o-mini"));

    let changed = crate::commands::cost::replace_closing_models_on(&harness.db, &agent.id, on_the_day()).unwrap();
    assert_eq!(changed.current_version, agent.current_version + 1, "a new version");
    let versions = harness.db.list_agent_versions(&agent.id).unwrap();
    assert!(versions
        .iter()
        .any(|version| version.change_summary == "Moved off closing models: gpt-4o-mini to gpt-5.4-mini"));

    // A schedule on this computer runs the current version: the new version is enough.
    let run = harness.runs.start_run(&agent.id, RunTrigger::Schedule, json!({"question": "Hi?"})).await.unwrap();
    wait_for_status(&harness.sink, &run.id, RunStatus::Succeeded).await;
    assert_eq!(models_asked(&server), ["gpt-5.4-mini"]);

    // The old version stays and can be restored.
    let restored = harness.db.restore_agent_version(&agent.id, agent.current_version).unwrap();
    assert!(restored.flow_yaml.contains("gpt-4o-mini"));
}

/// The fake's answer: what Anthropic's Messages API answers on `today`. `down`: it answers 529 to that model.
fn anthropic_on(today: NaiveDate, down: Option<&'static str>, request: &FakeRequest) -> FakeResponse {
    let body = request.json();
    let model = body["model"].as_str().unwrap_or_default().to_owned();
    if down == Some(model.as_str()) {
        return FakeResponse::json(
            529,
            &json!({"type": "error", "error": {"type": "overloaded_error", "message": "Overloaded"}}),
        );
    }
    if crate::model_lifecycle::closing("anthropic", &model, today).is_some_and(|closing| closing.closed) {
        return FakeResponse::json(
            404,
            &json!({"type": "error", "error": {"type": "not_found_error", "message": format!("model: {model}")}}),
        );
    }
    if let Some(problem) = crate::model_rules::fake_anthropic_refusal(&body) {
        return FakeResponse::json(
            400,
            &json!({"type": "error", "error": {"type": "invalid_request_error", "message": problem}}),
        );
    }
    let tool = body["tools"].as_array().and_then(|tools| tools.first()).cloned();
    let mut events =
        vec![json!({"type": "message_start", "message": {"usage": {"input_tokens": 10, "output_tokens": 0}}})];
    match &tool {
        Some(tool) if body["tool_choice"]["type"] == "tool" => {
            events.push(json!({"type": "content_block_start", "index": 0, "content_block": {"type": "tool_use", "id": "toolu_1", "name": tool["name"], "input": {}}}));
            events.push(json!({"type": "content_block_delta", "index": 0, "delta": {"type": "input_json_delta", "partial_json": "{\"city\":\"Bandung\"}"}}));
        }
        _ => {
            events.push(
                json!({"type": "content_block_start", "index": 0, "content_block": {"type": "text", "text": ""}}),
            );
            events.push(json!({"type": "content_block_delta", "index": 0, "delta": {"type": "text_delta", "text": "{\"city\": \"Bandung\"}"}}));
        }
    }
    let stop = if tool.is_some() && body["tool_choice"]["type"] == "tool" { "tool_use" } else { "end_turn" };
    events.push(json!({"type": "content_block_stop", "index": 0}));
    events.push(json!({"type": "message_delta", "delta": {"stop_reason": stop}, "usage": {"output_tokens": 5}}));
    events.push(json!({"type": "message_stop"}));
    let stream: String =
        events.iter().map(|event| format!("event: {}\ndata: {event}\n\n", event["type"].as_str().unwrap())).collect();
    FakeResponse::bytes(200, "text/event-stream", stream.into_bytes())
}

/// The model sources of the app: each provider's model wrapped as `credentials::build_keyed_model` does.
#[derive(Debug)]
struct Providers {
    openai: Arc<dyn ChatModel>,
    anthropic: Arc<dyn ChatModel>,
}

impl crate::engine::ModelRegistrySource for Providers {
    fn build_registry(&self, _credentials: &CredentialStore, _db: &Database) -> AppResult<ModelRegistry> {
        Ok(ModelRegistry::new().with("openai", self.openai.clone()).with("anthropic", self.anthropic.clone()))
    }
}

/// A harness whose OpenAI and Anthropic models talk to the fakes. `fitted`: wrapped as the app does on this
/// computer; without it the requests go as the saved document says, as an online copy sends them.
fn harness_with_both(openai: &FakeServer, anthropic: &FakeServer, today: fn() -> NaiveDate, fitted: bool) -> Harness {
    use graphrt_llm::anthropic::{AnthropicConfig, AnthropicModel};
    let mut config = AnthropicConfig::new("sk-ant-fake");
    config.base_url = anthropic.base_url.clone();
    let anthropic_model: Arc<dyn ChatModel> = Arc::new(AnthropicModel::new(config).expect("client"));
    let (openai_model, anthropic_model) = if fitted {
        (
            crate::model_rules::RuleFittedModel::around("openai", openai_model(openai)),
            crate::model_rules::RuleFittedModel::around("anthropic", anthropic_model),
        )
    } else {
        (openai_model(openai), anthropic_model)
    };
    let harness = harness_with_model(openai_model.clone());
    harness.credentials.set_api_key(ModelProvider::Anthropic, "sk-ant-fake").unwrap();
    let runs = RunManager::new(harness.db.clone(), harness.credentials.clone(), harness.sink.clone())
        .with_model_registry_source(Arc::new(Providers { openai: openai_model, anthropic: anthropic_model }))
        .with_today(today);
    Harness { runs, ..harness }
}

/// An agent on claude-opus-4-5 (served until 22 January 2027) with the settings the app's builder writes, thinking
/// turned off, and a step whose prompt ends with an assistant message (a prefill, which Opus 4.5 takes).
const OPUS_4_5: &str = r#"version: "1"
name: opus
graph:
  nodes:
    - { id: start, type: start, variables: [ { variable: q, type: paragraph, required: true } ] }
    - id: write
      type: llm
      model: { provider: anthropic, name: claude-opus-4-5, completion_params: { temperature: 0.2, max_tokens: 200, thinking: { type: disabled } } }
      prompt_template:
        - { role: user, text: "{{#start.q#}}" }
    - id: lead
      type: llm
      title: Start the answer
      model: { provider: anthropic, name: claude-opus-4-5 }
      prompt_template:
        - { role: user, text: "{{#start.q#}}" }
        - { role: assistant, text: "Answer:" }
    - id: pick
      type: parameter-extractor
      model: { provider: anthropic, name: claude-opus-4-5 }
      query: [start, q]
      parameters: [ { name: city, type: string, description: The city, required: true } ]
      instruction: Find the city
    - { id: end, type: end, outputs: [ { variable: city, value_selector: [pick, city] } ] }
  edges:
    - { source: start, target: write }
    - { source: write, target: lead }
    - { source: lead, target: pick }
    - { source: pick, target: end }
"#;

#[tokio::test]
async fn a_claude_agent_that_works_today_still_works_after_the_one_click_switch_also_online() {
    let (openai, anthropic) =
        (fake_openai(before_the_day()).await, FakeServer::start(|r| anthropic_on(day("2027-01-13"), None, r)).await);
    // Not fitted: the requests go exactly as the saved document says, as an online copy sends them.
    let harness = harness_with_both(&openai, &anthropic, before_the_day, false);
    let agent = create_agent(&harness.db, OPUS_4_5);
    let run = harness.runs.start_run(&agent.id, RunTrigger::Manual, json!({"q": "Ship it to Bandung"})).await.unwrap();
    wait_for_status(&harness.sink, &run.id, RunStatus::Succeeded).await;

    let switched = crate::commands::cost::replace_closing_models_on(&harness.db, &agent.id, before_the_day()).unwrap();
    assert!(
        switched.flow_yaml.contains("claude-opus-5-5")
            && !switched.flow_yaml.contains("temperature")
            && !switched.flow_yaml.contains("disabled"),
        "{}",
        switched.flow_yaml
    );
    assert!(switched.flow_yaml.contains("reasoning_mode: prompt"), "{}", switched.flow_yaml);
    // The step with a prefill stays on Opus 4.5, which takes it; the dialog names it.
    let document: Json = serde_saphyr::from_str(&switched.flow_yaml).unwrap();
    let lead = document["graph"]["nodes"].as_array().unwrap().iter().find(|node| node["id"] == "lead").unwrap();
    assert_eq!(lead["model"]["name"], "claude-opus-4-5");
    let run = harness.runs.start_run(&agent.id, RunTrigger::Manual, json!({"q": "Ship it to Bandung"})).await.unwrap();
    wait_for_status(&harness.sink, &run.id, RunStatus::Succeeded).await;
    // The fake refuses what Anthropic refuses: the request before the fit would have failed.
    let raw = crate::model_rules::fake_anthropic_refusal(&json!({"model": "claude-opus-5-5", "temperature": 0.2}));
    assert!(raw.is_some());
    let forced = json!({"model": "claude-opus-5-5", "tool_choice": {"type": "tool", "name": "x"}});
    assert!(crate::model_rules::fake_anthropic_refusal(&forced).is_some());
    let off = json!({"model": "claude-opus-5-5", "thinking": {"type": "disabled"}});
    assert!(crate::model_rules::fake_anthropic_refusal(&off).is_some());
    let prefill = json!({"model": "claude-opus-5-5", "messages": [{"role": "user", "content": "q"}, {"role": "assistant", "content": "Answer:"}]});
    assert!(crate::model_rules::fake_anthropic_refusal(&prefill).is_some());
    assert!(crate::model_rules::fake_anthropic_refusal(
        &json!({"model": "claude-opus-4-5", "messages": prefill["messages"]})
    )
    .is_none());
    let bodies: Vec<Json> = anthropic.requests_to("/v1/messages").iter().map(FakeRequest::json).collect();
    assert!(bodies
        .iter()
        .filter(|body| body["model"] == "claude-opus-5-5")
        .all(|body| crate::model_rules::fake_anthropic_refusal(body).is_none()));
}

#[tokio::test]
async fn a_switch_while_the_builder_changes_the_agent_is_refused() {
    let server = fake_openai(on_the_day()).await;
    let harness = harness_on(&server, on_the_day);
    let agent = create_agent(&harness.db, &answer_flow("gpt-4o-mini"));
    let guard = crate::agent_builder::edit_lock::begin_builder_edit(&agent.id);
    let refused = crate::commands::cost::replace_closing_models_on(&harness.db, &agent.id, on_the_day());
    assert!(matches!(refused, Err(AppError::BuilderBusy)), "{refused:?}");
    drop(guard);
    assert!(crate::commands::cost::replace_closing_models_on(&harness.db, &agent.id, on_the_day()).is_ok());
}

#[tokio::test]
async fn a_closed_backup_that_failed_is_named_and_a_closed_model_without_price_too() {
    let openai = fake_openai(on_the_day()).await;
    let anthropic = FakeServer::start(|r| anthropic_on(day("2027-01-14"), Some("claude-haiku-5-5"), r)).await;
    let harness = harness_with_both(&openai, &anthropic, on_the_day, true);
    let flow = answer_flow("gpt-4o-mini").replace(
        "{ provider: openai, name: gpt-4o-mini, completion_params: { max_tokens: 100 } }",
        "{ provider: anthropic, name: claude-haiku-5-5, fallbacks: [ { provider: openai, name: gpt-4o-mini } ] }",
    );
    let agent = create_agent(&harness.db, &flow);
    let run = harness.runs.start_run(&agent.id, RunTrigger::Manual, json!({"question": "Hi?"})).await.unwrap();
    wait_for_status(&harness.sink, &run.id, RunStatus::Failed).await;
    let failed = failed_events(&harness.db, &run.id);
    assert!(failed.iter().all(|event| event["error_type"] == "model_closed"), "{failed:?}");
    assert_eq!(failed[0]["closed_model"]["model"], "gpt-4o-mini");
    // Only what OpenAI said about the closed backup, not graphrt's account of the models it tried.
    assert_eq!(
        failed[0]["closed_model"]["providerMessage"],
        "The model `gpt-4o-mini` does not exist or you do not have access to it."
    );

    // A money limit and a closed model the app has no price for: graphrt stops before the call.
    let flow = answer_flow("gpt-4o-mini").replace(
        "{ provider: openai, name: gpt-4o-mini, completion_params: { max_tokens: 100 } }",
        "{ provider: anthropic, name: claude-3-haiku-20240307 }",
    );
    let agent = create_agent(&harness.db, &flow);
    let limit = crate::engine::spending::SpendingLimit { max_total_tokens: None, max_cost_micros: Some(100_000) };
    crate::engine::spending::save(&harness.db, &agent.id, limit).unwrap();
    let run = harness.runs.start_run(&agent.id, RunTrigger::Manual, json!({"question": "Hi?"})).await.unwrap();
    wait_for_status(&harness.sink, &run.id, RunStatus::Failed).await;
    let failed = failed_events(&harness.db, &run.id);
    assert_eq!(failed.last().unwrap()["error_type"], "model_closed", "{failed:?}");
    assert_eq!(failed.last().unwrap()["closed_model"]["replacement"], "claude-haiku-5-5");
    // Anthropic was never asked: nothing is shown as its words, and the sentence does not say it said anything.
    for event in &failed {
        assert!(event["closed_model"].get("providerMessage").is_none(), "{event}");
        assert!(!event["error"].as_str().unwrap().contains("said:"), "{event}");
    }
}

#[tokio::test]
async fn a_dated_model_name_with_a_money_limit_runs_on_this_computer() {
    let openai = fake_openai(before_the_day()).await;
    let anthropic = FakeServer::start(|r| anthropic_on(day("2027-01-13"), None, r)).await;
    let harness = harness_with_both(&openai, &anthropic, before_the_day, true);
    let flow = answer_flow("gpt-4o-mini").replace(
        "{ provider: openai, name: gpt-4o-mini, completion_params: { max_tokens: 100 } }",
        "{ provider: anthropic, name: claude-haiku-4-5-20251001 }",
    );
    let agent = create_agent(&harness.db, &flow);
    let limit = crate::engine::spending::SpendingLimit { max_total_tokens: None, max_cost_micros: Some(100_000) };
    crate::engine::spending::save(&harness.db, &agent.id, limit).unwrap();
    let run = harness.runs.start_run(&agent.id, RunTrigger::Manual, json!({"question": "Hi?"})).await.unwrap();
    wait_for_status(&harness.sink, &run.id, RunStatus::Succeeded).await;
}

fn extractor_flow(params: &str) -> String {
    format!(
        r#"version: "1"
name: city
graph:
  nodes:
    - {{ id: start, type: start, variables: [ {{ variable: message, type: paragraph, required: true }} ] }}
    - id: pick
      type: parameter-extractor
      model: {{ provider: openai, name: gpt-6-luna{params} }}
      query: [start, message]
      parameters: [ {{ name: city, type: string, description: The city, required: true }} ]
      instruction: Find the city
    - {{ id: end, type: end, outputs: [ {{ variable: city, value_selector: [pick, city] }} ] }}
  edges:
    - {{ source: start, target: pick }}
    - {{ source: pick, target: end }}
"#
    )
}

#[tokio::test]
async fn a_tool_step_on_gpt_6_luna_picked_by_hand_runs_on_this_computer_and_online() {
    let server = fake_openai(on_the_day()).await;
    // On this computer each request is fitted as it is sent (`RuleFittedModel`); the saved step stays as written.
    let fitted = harness_with_model(crate::model_rules::RuleFittedModel::around("openai", openai_model(&server)));
    let here = Harness { runs: fitted.runs.with_today(on_the_day), ..fitted };
    let agent = create_agent(&here.db, &extractor_flow(""));
    assert_eq!(agent.flow_yaml, extractor_flow(""), "saving keeps what was written");
    let run =
        here.runs.start_run(&agent.id, RunTrigger::Manual, json!({"message": "Ship it to Bandung"})).await.unwrap();
    wait_for_status(&here.sink, &run.id, RunStatus::Succeeded).await;
    assert_eq!(server.requests_to("/chat/completions").last().unwrap().json()["reasoning_effort"], "none");
    // Online nothing fits a request: the copy that goes online is fitted, and runs as it is sent.
    let online = harness_on(&server, on_the_day);
    let (copy, changes) = crate::agent_graph::model_fit::fit_document(&extractor_flow(""));
    assert_eq!(changes.len(), 1, "{changes:?}");
    let agent = create_agent(&online.db, &copy);
    let run =
        online.runs.start_run(&agent.id, RunTrigger::Manual, json!({"message": "Ship it to Bandung"})).await.unwrap();
    wait_for_status(&online.sink, &run.id, RunStatus::Succeeded).await;
    let last = server.requests_to("/chat/completions").last().unwrap().json();
    assert_eq!(last["reasoning_effort"], "none");
    assert_eq!(online.db.get_run(&run.id).unwrap().outputs.unwrap()["city"], "Bandung");
    // The fake refuses the request without it, as OpenAI does.
    let raw = json!({"model": "gpt-6-luna", "tools": [{"type": "function"}]});
    assert!(crate::model_rules::fake_openai_refusal(&raw).is_some());
}

/// A closed model in a workflow of an imported project: the step inside it, the main workflow's `workflow` step and
/// the run all say so, and name the project workflow whose file has to change (the one-click switch does not
/// change project files).
#[tokio::test]
async fn a_closed_model_in_a_project_workflow_is_explained_up_to_the_run() {
    const MAIN: &str = "version: \"1\"\nname: shop\ngraph:\n  nodes:\n    - { id: start, type: start }\n    - { id: ask, type: workflow, title: Ask, workflow: answer }\n    - { id: end, type: end, outputs: [ { variable: answer, value_selector: [ask, answer] } ] }\n  edges:\n    - { source: start, target: ask }\n    - { source: ask, target: end }\n";
    const LINKED: &str = "version: \"1\"\nname: answer\ngraph:\n  nodes:\n    - { id: start, type: start }\n    - { id: write, type: llm, title: Write the answer, model: { provider: openai, name: gpt-4o-mini }, prompt_template: [ { role: user, text: Hi } ] }\n    - { id: end, type: end, outputs: [ { variable: answer, value_selector: [write, text] } ] }\n  edges:\n    - { source: start, target: write }\n    - { source: write, target: end }\n";
    let server = fake_openai(on_the_day()).await;
    let harness = harness_on(&server, on_the_day);
    let home = tempfile::tempdir().unwrap();
    let project = home.path().join("shop");
    std::fs::create_dir_all(project.join("workflows")).unwrap();
    std::fs::write(project.join("workflows/shop.yaml"), MAIN).unwrap();
    std::fs::write(project.join("workflows/answer.yaml"), LINKED).unwrap();
    let plugins = crate::plugins::tests::Fixture::new();
    let agent = crate::projects::import(
        &project.to_string_lossy(),
        "workflows/shop.yaml",
        &plugins.service,
        &harness.credentials,
        &harness.db,
    )
    .unwrap();
    // The note names the project workflow and the main file.
    let note = crate::commands::cost::closing_models_of(&harness.db, &agent.id, None, on_the_day()).unwrap();
    assert!(note.models.is_empty());
    assert_eq!(note.project_workflows[0].workflow, "answer");
    assert_eq!(note.project.expect("an imported project").main_file, "workflows/shop.yaml");
    let run = harness.runs.start_run(&agent.id, RunTrigger::Manual, json!({})).await.unwrap();
    wait_for_status(&harness.sink, &run.id, RunStatus::Failed).await;
    let failed = failed_events(&harness.db, &run.id);
    assert!(failed.len() >= 3, "{failed:?}");
    assert!(failed.iter().all(|event| event["error_type"] == "model_closed"), "{failed:?}");
    let ended = failed.last().unwrap();
    assert_eq!(ended["type"], "run_failed");
    assert_eq!(ended["closed_model"]["workflow"], "answer");
    assert!(ended["error"].as_str().unwrap().contains("in the file of the project workflow answer"), "{ended}");
    let report = crate::problems::failed_run_report(&harness.db, &run.id).unwrap();
    assert_eq!(report.fix_steps[0], "Change the model to gpt-5.4-mini in the file of the project workflow answer");
}

/// The one-click switch on an imported project writes the main workflow file when the person lets the app write the
/// folder, as Restore does: a later change of a linked file then keeps the switch. Otherwise the note keeps naming the
/// main file until it changes, because the next change in the folder brings its model back.
#[tokio::test]
async fn the_switch_writes_the_project_folder_when_the_app_may() {
    const MAIN: &str = "version: \"1\"\nname: shop\ngraph:\n  nodes:\n    - { id: start, type: start }\n    - { id: write, type: llm, model: { provider: openai, name: gpt-4o-mini }, prompt_template: [ { role: user, text: Hi } ] }\n    - { id: ask, type: workflow, workflow: answer }\n    - { id: end, type: end, outputs: [] }\n  edges:\n    - { source: start, target: write }\n    - { source: write, target: ask }\n    - { source: ask, target: end }\n";
    const LINKED: &str = "version: \"1\"\nname: answer\ngraph:\n  nodes:\n    - { id: start, type: start }\n    - { id: write, type: llm, model: { provider: openai, name: gpt-4o-mini }, prompt_template: [ { role: user, text: Hi } ] }\n    - { id: end, type: end, outputs: [] }\n  edges:\n    - { source: start, target: write }\n    - { source: write, target: end }\n";
    let server = fake_openai(before_the_day()).await;
    let harness = harness_on(&server, before_the_day);
    let plugins = crate::plugins::tests::Fixture::new();
    let home = tempfile::tempdir().unwrap();
    for (folder, allowed) in [("kept", false), ("written", true)] {
        let project = home.path().join(folder);
        std::fs::create_dir_all(project.join("workflows")).unwrap();
        std::fs::write(project.join("workflows/shop.yaml"), MAIN).unwrap();
        std::fs::write(project.join("workflows/answer.yaml"), LINKED).unwrap();
        let agent = crate::projects::import(
            &project.to_string_lossy(),
            "workflows/shop.yaml",
            &plugins.service,
            &harness.credentials,
            &harness.db,
        )
        .unwrap();
        crate::projects::write_back::set_allowed(&harness.db, &agent.id, allowed).unwrap();
        let note = crate::commands::cost::closing_models_of(&harness.db, &agent.id, None, before_the_day()).unwrap();
        let files = note.project.expect("an imported project");
        assert_eq!((files.main_file.as_str(), files.writes_folder), ("workflows/shop.yaml", allowed));
        crate::commands::cost::replace_closing_models_on(&harness.db, &agent.id, before_the_day()).unwrap();
        let file = std::fs::read_to_string(project.join("workflows/shop.yaml")).unwrap();
        assert_eq!(file.contains("gpt-5.4-mini"), allowed, "{folder}: {file}");
        // After the switch the note still names the main file while it names the old model.
        let note = crate::commands::cost::closing_models_of(&harness.db, &agent.id, None, before_the_day()).unwrap();
        assert!(note.models.is_empty());
        assert_eq!(note.project.expect("an imported project").main_file_closing, !allowed, "{folder}");
        // The person changes the linked file as the note says; the next run reads the folder.
        std::fs::write(project.join("workflows/answer.yaml"), LINKED.replace("gpt-4o-mini", "gpt-5.4-mini")).unwrap();
        let (read, _) = crate::projects::prepare_run(&harness.db, harness.db.get_agent(&agent.id).unwrap()).unwrap();
        assert_eq!(read.flow_yaml.contains("gpt-5.4-mini"), allowed, "{folder}: {}", read.flow_yaml);
    }
}

/// A closed model inside a loop: the loop and the run say so. A closed step that was handled (the run goes on) and
/// another failure after it: the run's end is that other failure, not the closed model.
#[tokio::test]
async fn a_loop_says_it_and_a_later_other_failure_is_not_blamed_on_the_closed_model() {
    const LOOP: &str = r#"version: "1"
name: each
graph:
  nodes:
    - { id: start, type: start, variables: [ { variable: places, type: "array[string]", required: true } ] }
    - { id: each, type: iteration, iterator_selector: [start, places], output_selector: [write, text], is_parallel: false }
    - { id: each_start, type: iteration-start, parent: each }
    - id: write
      type: llm
      parent: each
      model: { provider: openai, name: gpt-4o-mini }
      prompt_template:
        - { role: user, text: "{{#each.item#}}" }
    - { id: end, type: end, outputs: [ { variable: texts, value_selector: [each, output] } ] }
  edges:
    - { source: start, target: each }
    - { source: each_start, target: write }
    - { source: each, target: end }
"#;
    let server = fake_openai(on_the_day()).await;
    let harness = harness_on(&server, on_the_day);
    let agent = create_agent(&harness.db, LOOP);
    let run = harness.runs.start_run(&agent.id, RunTrigger::Manual, json!({"places": ["Bandung"]})).await.unwrap();
    wait_for_status(&harness.sink, &run.id, RunStatus::Failed).await;
    let failed = failed_events(&harness.db, &run.id);
    assert!(failed.iter().all(|event| event["error_type"] == "model_closed"), "{failed:?}");
    assert!(failed.iter().any(|event| event["node_id"] == "each"), "{failed:?}");

    // The closed step is handled by its own error branch; a later step on a model the provider refuses for
    // another reason ends the run.
    let handled = answer_flow("gpt-4o-mini")
        .replace(
            "completion_params: { max_tokens: 100 } }",
            "completion_params: { max_tokens: 100 } }\n      error_strategy: default-value\n      default_value: { text: none }",
        )
        .replace("    - { id: end, type: end", "    - { id: other, type: llm, model: { provider: openai, name: gpt-made-up }, prompt_template: [ { role: user, text: hi } ] }\n    - { id: end, type: end")
        .replace("    - { source: write, target: end }", "    - { source: write, target: other }\n    - { source: other, target: end }");
    let agent = create_agent(&harness.db, &handled);
    let run = harness.runs.start_run(&agent.id, RunTrigger::Manual, json!({"question": "Hi?"})).await.unwrap();
    wait_for_status(&harness.sink, &run.id, RunStatus::Failed).await;
    let ended = failed_events(&harness.db, &run.id).into_iter().last().unwrap();
    assert_eq!(ended["type"], "run_failed");
    assert_ne!(ended["error_type"], "model_closed", "{ended}");
    assert!(ended.get("closed_model").is_none(), "{ended}");
}
