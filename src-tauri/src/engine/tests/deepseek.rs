//! A person with only a DeepSeek key, against a fake DeepSeek server that answers as DeepSeek's pages say
//! (`model_rules::fake_deepseek_refusal`, written from those pages and not from the app's rules): the retired names
//! `deepseek-chat` and `deepseek-reasoner` get DeepSeek's error, `deepseek-flash` thinks unless thinking is turned off,
//! and in thinking mode it refuses a forced tool and a request with tools whose earlier turns lack their
//! `reasoning_content` (graphrt does not send it back). No real model is called and no key is read.

use std::sync::Arc;

use chrono::NaiveDate;
use graphrt_llm::openai::{OpenAiConfig, OpenAiModel};
use serde_json::{json, Value as Json};

use super::*;
use crate::conversations::channels::fake_http::{FakeRequest, FakeResponse, FakeServer};
use crate::model_rules::{fake_deepseek_refusal, fake_deepseek_thinks, AppRequestModel, RuleFittedModel};

fn day(text: &str) -> NaiveDate {
    NaiveDate::parse_from_str(text, "%Y-%m-%d").expect("a date")
}

/// A day after DeepSeek retired the old names (24 July 2026).
fn after_the_day() -> NaiveDate {
    day("2026-12-29")
}

fn before_the_day() -> NaiveDate {
    day("2026-07-23")
}

/// What the fake thinks, in tokens, before it answers: thinking counts in `max_tokens` (DeepSeek's default limit is
/// 8K without and 64K with thinking), so under a smaller limit the answer is empty with finish reason `length`.
const THINKING_TOKENS: u64 = 500;

/// The fake's answer. `status`: what it answers a retired name with (DeepSeek's error codes page has 400 and 422
/// for a request it refuses). `reply`: its text. A request with tools and no tool result yet gets a call of the
/// first tool.
fn deepseek(status: u16, reply: &str, request: &FakeRequest) -> FakeResponse {
    let body = request.json();
    if let Some((refused_with, error)) = fake_deepseek_refusal(&body) {
        let retired = error["error"]["message"] == "Model Not Exist";
        return FakeResponse::json(if retired { status } else { refused_with }, &error);
    }
    let model = body["model"].as_str().unwrap_or_default().to_owned();
    let tools = body["tools"].as_array().cloned().unwrap_or_default();
    let answered = body["messages"].as_array().is_some_and(|messages| messages.iter().any(|m| m["role"] == "tool"));
    let mut deltas = Vec::new();
    let thinks = fake_deepseek_thinks(&body);
    if thinks {
        deltas.push(json!({"role": "assistant", "reasoning_content": "Let me think."}));
    }
    let spent = thinks && body["max_tokens"].as_u64().is_some_and(|limit| limit < THINKING_TOKENS);
    let finish = match tools.first() {
        _ if spent => "length",
        Some(tool) if !answered => {
            deltas.push(json!({"role": "assistant", "tool_calls": [{
                "index": 0, "id": "call_1", "type": "function",
                "function": {"name": tool["function"]["name"], "arguments": "{\"text\":\"Bandung\"}"}
            }]}));
            "tool_calls"
        }
        _ => {
            deltas.push(json!({"role": "assistant", "content": reply}));
            "stop"
        }
    };
    let mut stream = String::new();
    for delta in deltas {
        let chunk = json!({"id": "d1", "object": "chat.completion.chunk", "model": model, "choices": [{"index": 0, "delta": delta, "finish_reason": null}]});
        stream.push_str(&format!("data: {chunk}\n\n"));
    }
    let last = json!({"id": "d1", "object": "chat.completion.chunk", "model": model,
        "choices": [{"index": 0, "delta": {}, "finish_reason": finish}],
        "usage": {"prompt_tokens": 10, "completion_tokens": 5, "total_tokens": 15}});
    stream.push_str(&format!("data: {last}\n\ndata: [DONE]\n\n"));
    FakeResponse::bytes(200, "text/event-stream", stream.into_bytes())
}

async fn fake_deepseek(status: u16, reply: impl Into<String>) -> FakeServer {
    let reply: String = reply.into();
    FakeServer::start(move |request| deepseek(status, &reply, request)).await
}

/// DeepSeek's client as `credentials::build_keyed_model` builds it, at the fake's address. `fitted`: with the
/// request rules of this computer; without them requests go as the saved document says, as an online copy sends
/// them.
fn deepseek_model(server: &FakeServer, fitted: bool) -> Arc<dyn ChatModel> {
    let model: Arc<dyn ChatModel> =
        Arc::new(OpenAiModel::new(OpenAiConfig::new(server.base_url.clone(), Some("sk-fake".into()))).expect("client"));
    if fitted {
        RuleFittedModel::around("deepseek", model)
    } else {
        model
    }
}

#[derive(Debug)]
struct DeepseekOnly(Arc<dyn ChatModel>);

impl crate::engine::ModelRegistrySource for DeepseekOnly {
    fn build_registry(&self, _credentials: &CredentialStore, _db: &Database) -> AppResult<ModelRegistry> {
        Ok(ModelRegistry::new().with("deepseek", self.0.clone()))
    }
}

/// A computer with only a DeepSeek key.
fn harness(server: &FakeServer, fitted: bool, today: fn() -> NaiveDate) -> Harness {
    let db = Arc::new(Database::open_in_memory().unwrap());
    let credentials = Arc::new(CredentialStore::in_memory());
    credentials.set_api_key(ModelProvider::Deepseek, "sk-fake").unwrap();
    let sink = Arc::new(CollectingSink::default());
    let runs = RunManager::new(db.clone(), credentials.clone(), sink.clone())
        .with_model_registry_source(Arc::new(DeepseekOnly(deepseek_model(server, fitted))))
        .with_today(today);
    Harness { db, credentials, sink, runs }
}

fn bodies(server: &FakeServer) -> Vec<Json> {
    server.requests_to("/chat/completions").iter().map(FakeRequest::json).collect()
}

fn failed_events(db: &Database, run_id: &str) -> Vec<Json> {
    db.list_run_events(run_id)
        .unwrap()
        .into_iter()
        .map(|event| event.event)
        .filter(|event| event["type"] == "node_failed" || event["type"] == "run_failed")
        .collect()
}

const SIMPLE_ANSWER: &str = include_str!("../../../fixtures/flows/simple_answer.yaml");

fn simple_answer_on(model: &str) -> String {
    SIMPLE_ANSWER
        .replace("provider: openai\n        name: gpt-4o-mini", &format!("provider: deepseek\n        name: {model}"))
}

#[tokio::test]
async fn a_deepseek_key_alone_builds_and_runs_an_agent() {
    let flow = simple_answer_on("deepseek-flash");
    assert!(flow.contains("name: deepseek-flash"), "{flow}");
    let reply = format!("This agent answers a question.\nAgent name: Answers\n```yaml\n{flow}```\n");
    let server = fake_deepseek(400, reply).await;
    let here = harness(&server, true, after_the_day);
    let choice = crate::credentials::default_model(&here.credentials, &here.db).unwrap();
    assert_eq!((choice.provider, choice.name.as_str()), (ModelProvider::Deepseek, "deepseek-flash"));

    // The builder's model as `agent_builder::resolve_builder_model` wraps it.
    let builder = crate::agent_builder::BuilderModel {
        model: AppRequestModel::around("deepseek", deepseek_model(&server, true)),
        choice,
        available_providers: vec!["deepseek".into()],
    };
    let request = crate::agent_builder::BuildRequest {
        description: "Answer a question in a few sentences".into(),
        kind: Some(AgentKind::Task),
        ..Default::default()
    };
    let agent = crate::agent_builder::build_agent_with_model(&here.db, &builder, request, &|_| {}).await.unwrap();
    assert!(agent.flow_yaml.contains("deepseek-flash"), "{}", agent.flow_yaml);
    let built = bodies(&server);
    assert!(!built.is_empty());
    // The builder was written for deepseek-chat, which did not think: it asks without thinking.
    assert!(built.iter().all(|body| body["model"] == "deepseek-flash" && !fake_deepseek_thinks(body)), "{built:?}");

    let run = here.runs.start_run(&agent.id, RunTrigger::Manual, json!({"question": "Where?"})).await.unwrap();
    wait_for_status(&here.sink, &run.id, RunStatus::Succeeded).await;
    let step = bodies(&server).last().cloned().unwrap();
    assert!(fake_deepseek_thinks(&step), "the agent's own step thinks as DeepSeek does by default: {step}");
    assert!(step.get("max_tokens").is_none(), "the builder's example sets no limit: {step}");
    let result = here.db.get_run(&run.id).unwrap().outputs.unwrap()["result"].clone();
    assert!(result.as_str().is_some_and(|text| text.contains("answers a question")), "{result}");

    // The limit the example used to show: the thinking spends it and the answer is empty.
    let capped = create_agent(&here.db, &flow.replace("{ temperature: 0.2 }", "{ temperature: 0.2, max_tokens: 400 }"));
    let run = here.runs.start_run(&capped.id, RunTrigger::Manual, json!({"question": "Where?"})).await.unwrap();
    wait_for_status(&here.sink, &run.id, RunStatus::Succeeded).await;
    assert_eq!(here.db.get_run(&run.id).unwrap().outputs.unwrap()["result"], "");
}

/// A step whose answer has fields (`structured_output`), on deepseek-flash.
const STRUCTURED: &str = r#"version: "1"
name: city
graph:
  nodes:
    - { id: start, type: start, variables: [ { variable: message, type: paragraph, required: true } ] }
    - id: pick
      type: llm
      title: Pick the city
      model: { provider: deepseek, name: deepseek-flash }
      prompt_template:
        - { role: user, text: "Which city? {{#start.message#}}" }
      structured_output:
        schema:
          type: object
          required: [city]
          properties:
            city: { type: string }
    - { id: end, type: end, outputs: [ { variable: city, value_selector: [pick, structured_output, city] } ] }
  edges:
    - { source: start, target: pick }
    - { source: pick, target: end }
"#;

#[tokio::test]
async fn a_structured_answer_runs_here_as_json_object_and_the_online_check_says_it_fails_there() {
    let server = fake_deepseek(400, "{\"city\": \"Bandung\"}").await;
    let here = harness(&server, true, after_the_day);
    let agent = create_agent(&here.db, STRUCTURED);
    let run = here.runs.start_run(&agent.id, RunTrigger::Manual, json!({"message": "Ship to Bandung"})).await.unwrap();
    wait_for_status(&here.sink, &run.id, RunStatus::Succeeded).await;
    assert_eq!(here.db.get_run(&run.id).unwrap().outputs.unwrap()["city"], "Bandung");
    let sent = bodies(&server).last().cloned().unwrap();
    assert_eq!(sent["response_format"], json!({"type": "json_object"}));
    let last = sent["messages"].as_array().unwrap().last().unwrap()["content"].as_str().unwrap().to_owned();
    assert!(
        last.starts_with("Which city? Ship to Bandung") && last.contains("JSON") && last.contains("\"city\""),
        "{last}"
    );

    // Online the schema goes as it is, and DeepSeek refuses it; the check before it goes online says so.
    let (copy, changes) = crate::agent_graph::model_fit::fit_document(STRUCTURED);
    assert_eq!(copy, STRUCTURED, "nothing in a saved step can fit it");
    assert_eq!(changes.len(), 1, "{changes:?}");
    let line = crate::deploy::compatibility::describe_fit_change(None, &changes[0]);
    assert!(
        line.starts_with("Pick the city: deepseek-flash takes no JSON schema") && line.contains("fails online"),
        "{line}"
    );
    let online = harness(&server, false, after_the_day);
    let agent = create_agent(&online.db, STRUCTURED);
    let run =
        online.runs.start_run(&agent.id, RunTrigger::Manual, json!({"message": "Ship to Bandung"})).await.unwrap();
    wait_for_status(&online.sink, &run.id, RunStatus::Failed).await;
    let failed = failed_events(&online.db, &run.id);
    assert!(failed.iter().any(|event| event["error"].as_str().is_some_and(|error| error.contains("response_format"))));
}

/// graphrt's reply check asks the reply's model in `14 * sentences + 16` tokens (30 for one sentence): with the
/// overlay's thinking off it answers, with thinking on the fake spends them and answers nothing.
#[tokio::test]
async fn the_reply_check_of_a_deepseek_chatbot_gets_an_answer_within_its_small_limit() {
    let server = fake_deepseek(400, "1. [1] ALL").await;
    let model = deepseek_model(&server, true);
    let reply_step = "version: \"1\"\nname: bot\ngraph:\n  nodes:\n    - { id: start, type: start, variables: [ { variable: message, type: paragraph, required: true } ] }\n    - { id: write, type: llm, model: { provider: deepseek, name: deepseek-flash }, prompt_template: [ { role: user, text: \"{{#start.message#}}\" } ] }\n    - { id: reply, type: answer, answer: \"{{#write.text#}}\" }\n    - { id: end, type: end, outputs: [] }\n  edges:\n    - { source: start, target: write }\n    - { source: write, target: reply }\n    - { source: reply, target: end }\n";
    let mut workflow = graphrt_core::Workflow::parse(reply_step).unwrap();
    assert_eq!(crate::chatbot_setup::grounding::ground_replies(&mut workflow, "sys"), ["write"]);
    let overlaid: Json = serde_json::from_str(&workflow.to_json().unwrap()).unwrap();
    let write =
        overlaid["graph"]["nodes"].as_array().unwrap().iter().find(|node| node["id"] == "write").unwrap().clone();
    assert_eq!(write["grounding"]["confirm"], "model");
    let confirm = |params: &Json| {
        let mut request =
            graphrt_llm::ChatRequest::new("deepseek-flash", vec![graphrt_llm::Message::user("Which fact says it?")])
                .with_max_tokens(30);
        for (key, value) in params.as_object().into_iter().flatten() {
            request.extra.insert(key.clone(), value.clone());
        }
        request
    };
    let checked =
        graphrt_llm::collect(model.chat(confirm(&write["model"]["completion_params"])).await.unwrap(), |_| {})
            .await
            .unwrap();
    assert_eq!(checked.text, "1. [1] ALL");
    let thinking = graphrt_llm::collect(model.chat(confirm(&json!({}))).await.unwrap(), |_| {}).await.unwrap();
    assert_eq!(thinking.text, "", "without the overlay the thinking spends the 30 tokens");
}

/// A lead whose agent step has a helper agent as its tool, both on `model`.
fn lead_flow(helper_id: &str, model: &str) -> String {
    format!(
        r#"version: "1"
name: lead
graph:
  nodes:
    - {{ id: start, type: start }}
    - id: coordinator
      type: agent
      title: Ask the helper
      model: {{ provider: deepseek, name: {model} }}
      instruction: "Hand the text to your helper."
      query: "Go"
      tools: ["agents/{helper_id}"]
    - id: end
      type: end
      outputs:
        - {{ variable: text, value_selector: [coordinator, text] }}
  edges:
    - {{ source: start, target: coordinator }}
    - {{ source: coordinator, target: end }}
"#
    )
}

const HELPER_FLOW: &str = r#"version: "1"
name: helper
graph:
  nodes:
    - { id: start, type: start, variables: [ { variable: text, type: paragraph, required: true } ] }
    - id: write
      type: llm
      model: { provider: deepseek, name: deepseek-flash }
      prompt_template:
        - { role: user, text: "Summarize: {{#start.text#}}" }
    - { id: end, type: end, outputs: [ { variable: summary, value_selector: [write, text] } ] }
  edges:
    - { source: start, target: write }
    - { source: write, target: end }
"#;

#[tokio::test]
async fn an_agent_step_with_tools_runs_two_turns_on_this_computer_and_online() {
    let server = fake_deepseek(400, "Done").await;
    // On this computer each request with tools goes with thinking off.
    let here = harness(&server, true, after_the_day);
    let helper = create_agent(&here.db, HELPER_FLOW);
    let lead = create_agent(&here.db, &lead_flow(&helper.id, "deepseek-flash"));
    let run = here.runs.start_run(&lead.id, RunTrigger::Manual, json!({})).await.unwrap();
    wait_for_status(&here.sink, &run.id, RunStatus::Succeeded).await;
    let sent = bodies(&server);
    let with_tools: Vec<&Json> = sent.iter().filter(|body| body["tools"].is_array()).collect();
    assert_eq!(with_tools.len(), 2, "two turns of the agent step: {sent:?}");
    assert!(with_tools.iter().all(|body| body["thinking"] == json!({"type": "disabled"})), "{with_tools:?}");
    assert!(with_tools[1]["messages"].as_array().unwrap().iter().any(|message| message["role"] == "tool"));
    // The helper's step has no tools: it thinks.
    assert!(sent.iter().any(|body| !body["tools"].is_array() && fake_deepseek_thinks(body)));

    // Online nothing fits a request: the copy that goes online asks without thinking in its saved step.
    let online = harness(&server, false, after_the_day);
    let helper = create_agent(&online.db, HELPER_FLOW);
    let raw = lead_flow(&helper.id, "deepseek-flash");
    let (copy, changes) = crate::agent_graph::model_fit::fit_document(&raw);
    assert_eq!(changes.len(), 1, "{changes:?}");
    assert_eq!(changes[0].fix, crate::model_rules::Fix::TurnThinkingOff { tools: true });
    assert!(crate::deploy::compatibility::describe_fit_change(None, &changes[0]).contains("thinking is turned off"));
    let lead = create_agent(&online.db, &copy);
    let run = online.runs.start_run(&lead.id, RunTrigger::Manual, json!({})).await.unwrap();
    wait_for_status(&online.sink, &run.id, RunStatus::Succeeded).await;

    // Sent as written, the second turn is refused as DeepSeek refuses it: graphrt does not send the thinking back.
    let lead = create_agent(&online.db, &raw);
    let run = online.runs.start_run(&lead.id, RunTrigger::Manual, json!({})).await.unwrap();
    wait_for_status(&online.sink, &run.id, RunStatus::Failed).await;
    let failed = failed_events(&online.db, &run.id);
    assert!(failed
        .iter()
        .any(|event| event["error"].as_str().is_some_and(|error| error.contains("reasoning_content"))));
}

/// One step on each retired name.
const OLD_NAMES: &str = r#"version: "1"
name: old
graph:
  nodes:
    - { id: start, type: start, variables: [ { variable: q, type: paragraph, required: true } ] }
    - id: write
      type: llm
      title: Write the answer
      model: { provider: deepseek, name: deepseek-chat, completion_params: { temperature: 0.3 } }
      prompt_template:
        - { role: user, text: "{{#start.q#}}" }
    - id: think
      type: llm
      title: Think it through
      model: { provider: deepseek, name: deepseek-reasoner }
      prompt_template:
        - { role: user, text: "{{#write.text#}}" }
    - { id: end, type: end, outputs: [ { variable: answer, value_selector: [think, text] } ] }
  edges:
    - { source: start, target: write }
    - { source: write, target: think }
    - { source: think, target: end }
"#;

#[tokio::test]
async fn a_step_on_a_retired_name_says_deepseek_shut_it_down_whatever_status_deepseek_answers() {
    for status in [400, 422] {
        let server = fake_deepseek(status, "Bandung").await;
        let here = harness(&server, true, after_the_day);
        let agent = create_agent(&here.db, OLD_NAMES);
        let run = here.runs.start_run(&agent.id, RunTrigger::Manual, json!({"q": "Where?"})).await.unwrap();
        wait_for_status(&here.sink, &run.id, RunStatus::Failed).await;
        let failed = failed_events(&here.db, &run.id);
        assert_eq!(failed.len(), 2, "{failed:?}");
        for event in &failed {
            assert_eq!(event["error_type"], "model_closed", "{status}: {event}");
            assert_eq!(
                event["closed_model"],
                json!({"provider": "deepseek", "model": "deepseek-chat", "closes": "2026-07-24", "replacement": "deepseek-flash",
                    "providerMessage": "Model Not Exist"})
            );
            let error = event["error"].as_str().unwrap();
            assert!(error.starts_with("DeepSeek shut down the model deepseek-chat on 24 July 2026"), "{error}");
            assert!(
                error.contains("switch its steps to deepseek-flash") && error.contains("Model Not Exist"),
                "{error}"
            );
        }
        let report = crate::problems::failed_run_report(&here.db, &run.id).unwrap();
        assert!(report.title.contains("DeepSeek shut down deepseek-chat"), "{}", report.title);
    }
    // The answer alone never makes a model closed: before the day the list does not say so.
    let server = fake_deepseek(400, "Bandung").await;
    let early = harness(&server, true, before_the_day);
    let agent = create_agent(&early.db, OLD_NAMES);
    let run = early.runs.start_run(&agent.id, RunTrigger::Manual, json!({"q": "Where?"})).await.unwrap();
    wait_for_status(&early.sink, &run.id, RunStatus::Failed).await;
    assert!(failed_events(&early.db, &run.id).iter().all(|event| event["error_type"] == "model_bad_request"));
}

#[tokio::test]
async fn after_the_switch_both_old_names_run_on_this_computer_and_online() {
    let server = fake_deepseek(400, "Bandung").await;
    for fitted in [true, false] {
        let harness = harness(&server, fitted, after_the_day);
        let agent = create_agent(&harness.db, OLD_NAMES);
        let switched =
            crate::commands::cost::replace_closing_models_on(&harness.db, &agent.id, after_the_day()).unwrap();
        // Online the copy of the switched version is fitted again before it goes: nothing more to change here.
        let (copy, changes) = crate::agent_graph::model_fit::fit_document(&switched.flow_yaml);
        assert!(changes.is_empty(), "{changes:?}");
        assert_eq!(copy, switched.flow_yaml);
        let before = bodies(&server).len();
        let run = harness.runs.start_run(&agent.id, RunTrigger::Manual, json!({"q": "Where?"})).await.unwrap();
        wait_for_status(&harness.sink, &run.id, RunStatus::Succeeded).await;
        let sent = &bodies(&server)[before..];
        assert_eq!(sent.len(), 2, "{sent:?}");
        // The step that was on deepseek-chat does not think, as before; the one on deepseek-reasoner still does.
        assert_eq!((&sent[0]["model"], &sent[0]["thinking"]), (&json!("deepseek-flash"), &json!({"type": "disabled"})));
        assert_eq!(sent[0]["temperature"], 0.3);
        assert!(fake_deepseek_thinks(&sent[1]) && sent[1]["model"] == "deepseek-flash", "{}", sent[1]);
    }
}
