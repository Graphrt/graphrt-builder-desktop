use graphrt_core::tool::ToolSpec;
use graphrt_llm::Message;
use serde_json::json;

use super::*;

fn request(model: &str) -> ChatRequest {
    ChatRequest::new(model, vec![Message::user("Hi")])
}

fn tool() -> ToolSpec {
    ToolSpec::new("lookup", "Looks something up", json!({"type": "object"}))
}

#[test]
fn every_rule_names_the_vendor_page_it_was_read_from() {
    let sources = model_lifecycle::rule_sources();
    assert!(!sources.is_empty());
    for (names, count) in sources {
        assert!(count > 0, "{names} has no source");
    }
}

#[test]
fn claude_4_7_and_later_get_no_sampling_settings_and_no_thinking_budget() {
    let mut asked = request("claude-opus-5-5").with_temperature(0.2);
    asked.top_p = Some(0.9);
    asked.extra.insert("top_k".into(), json!(40));
    asked.extra.insert("thinking".into(), json!({"type": "enabled", "budget_tokens": 2000}));
    let sent = fit_request("anthropic", asked);
    assert_eq!((sent.temperature, sent.top_p), (None, None));
    assert!(sent.extra.get("top_k").is_none() && sent.extra.get("thinking").is_none(), "{:?}", sent.extra);
    // A dated name counts as its model, Haiku 5.5 too.
    assert_eq!(fit_request("anthropic", request("claude-haiku-5-5-20260601").with_temperature(0.0)).temperature, None);
    // Claude Opus 4.5 takes 0 to 1 without thinking: nothing changes.
    assert_eq!(fit_request("anthropic", request("claude-opus-4-5").with_temperature(0.2)).temperature, Some(0.2));
    // The rules are per provider: the same name on Bedrock or the router is left alone.
    assert_eq!(fit_request("graphrt", request("claude-opus-5-5").with_temperature(0.2)).temperature, Some(0.2));
}

#[test]
fn a_forced_tool_becomes_a_free_choice_only_where_the_model_refuses_it() {
    let forced =
        |model: &str| request(model).with_tools(vec![tool()]).with_tool_choice(ToolChoice::Tool("lookup".into()));
    assert_eq!(fit_request("anthropic", forced("claude-sonnet-5-6")).tool_choice, Some(ToolChoice::Auto));
    assert_eq!(
        fit_request("anthropic", forced("claude-opus-4-8")).tool_choice,
        Some(ToolChoice::Tool("lookup".into()))
    );
    assert_eq!(
        fit_request("anthropic", forced("claude-haiku-5-5")).tool_choice,
        Some(ToolChoice::Tool("lookup".into()))
    );
}

#[test]
fn gpt_5_4_takes_tools_only_without_reasoning_and_never_minimal() {
    let with_tools = request("gpt-5.4-mini").with_tools(vec![tool()]).with_extra("reasoning_effort", json!("low"));
    assert_eq!(fit_request("openai", with_tools).extra["reasoning_effort"], "none");
    // Without tools a known effort stays, `minimal` becomes `low`.
    let low = fit_request("openai", request("gpt-5.4").with_extra("reasoning_effort", json!("low")));
    assert_eq!(low.extra["reasoning_effort"], "low");
    let minimal = fit_request("openai", request("gpt-5.4").with_extra("reasoning_effort", json!("minimal")));
    assert_eq!(minimal.extra["reasoning_effort"], "low");
    // Tools without an effort: the default is none, nothing is added.
    let plain = fit_request("openai", request("gpt-5.4-mini").with_tools(vec![tool()]));
    assert!(plain.extra.get("reasoning_effort").is_none());
    // A temperature at the default effort none stays; with effort low it goes.
    assert_eq!(fit_request("openai", request("gpt-5.4-mini").with_temperature(0.2)).temperature, Some(0.2));
    let reasoning = request("gpt-5.4-mini").with_temperature(0.2).with_extra("reasoning_effort", json!("low"));
    assert_eq!(fit_request("openai", reasoning).temperature, None);
}

#[test]
fn gpt_6_luna_with_a_temperature_or_tools_asks_for_no_reasoning() {
    // The guided builder's plan request: a temperature and no effort, on a model that reasons by default.
    let plan = fit_request("openai", request("gpt-6-luna").with_temperature(0.2));
    assert_eq!((plan.temperature, &plan.extra["reasoning_effort"]), (Some(0.2), &json!("none")));
    // The full builder asks for low reasoning and sends no temperature: it stays.
    let full = fit_request("openai", request("gpt-6-luna").with_extra("reasoning_effort", json!("low")));
    assert_eq!(full.extra["reasoning_effort"], "low");
    let tools = fit_request("openai", request("gpt-6-luna").with_tools(vec![tool()]));
    assert_eq!(tools.extra["reasoning_effort"], "none");
    // A model without a rule is sent as asked.
    let old = fit_request("openai", request("gpt-4o-mini").with_temperature(0.2).with_tools(vec![tool()]));
    assert_eq!((old.temperature, old.extra.get("reasoning_effort")), (Some(0.2), None));
}

#[test]
fn the_later_openai_models_take_tools_only_without_reasoning() {
    for model in ["gpt-5.4-nano", "gpt-5.5", "gpt-5.6", "gpt-5.6-sol", "gpt-5.6-terra", "gpt-5.6-luna", "gpt-6-sol"] {
        let asked = request(model).with_tools(vec![tool()]).with_extra("reasoning_effort", json!("high"));
        assert_eq!(fit_request("openai", asked).extra["reasoning_effort"], "none", "{model}");
        let raw = json!({"model": model, "tools": [{"type": "function"}], "reasoning_effort": "high"});
        assert!(fake_openai_refusal(&raw).is_some(), "{model}");
    }
    // Models that take no tools in Chat Completions at all get no rule: nothing here could make them work.
    assert!(model_lifecycle::rule_for("openai", "gpt-6.1-terra").is_none());
}

#[test]
fn claude_thinking_off_goes_where_it_is_refused_and_a_prefill_is_never_rewritten() {
    let off = |model: &str| request(model).with_extra("thinking", json!({"type": "disabled"}));
    assert!(fit_request("anthropic", off("claude-opus-5-5")).extra.get("thinking").is_none());
    assert!(fit_request("anthropic", off("claude-fable-5")).extra.get("thinking").is_none());
    // Haiku 5.5 and Opus 4.5 take it.
    assert!(fit_request("anthropic", off("claude-haiku-5-5")).extra.get("thinking").is_some());
    assert!(fit_request("anthropic", off("claude-opus-4-5")).extra.get("thinking").is_some());
    let prefill = ChatRequest::new("claude-opus-5-5", vec![Message::user("q"), Message::assistant("Answer:")]);
    assert_eq!(fit_request("anthropic", prefill.clone()).messages, prefill.messages);
    let rule = model_lifecycle::rule_for("anthropic", "claude-opus-5-5").expect("a rule");
    assert_eq!(decide(rule, &request_settings(&prefill)), [Fix::EndsWithAssistant]);
    // A name with a non-breaking hyphen is cut by characters: no rule, and no panic.
    assert!(model_lifecycle::rule_for("anthropic", "claude\u{2011}opus\u{2011}5\u{2011}5").is_none());
    assert_eq!(model_lifecycle::base_model("gpt\u{2011}4o\u{2011}mini"), "gpt\u{2011}4o\u{2011}mini");
}

#[test]
fn decide_explains_each_change() {
    let rule = model_lifecycle::rule_for("anthropic", "claude-opus-5-5").expect("a rule");
    let settings = Settings { temperature: true, forced_tool: true, sends_tools: true, ..Settings::default() };
    assert_eq!(decide(rule, &settings), [Fix::RemoveSampling { setting: "temperature".into() }, Fix::NoForcedTool]);
    let luna = model_lifecycle::rule_for("openai", "gpt-6-luna").expect("a rule");
    let effort = Settings { effort: Some("minimal".into()), sends_tools: true, ..Settings::default() };
    assert_eq!(
        decide(luna, &effort),
        [
            Fix::SetEffort { key: EffortKey::ReasoningEffort, from: None, to: "none".into(), tools: true },
            Fix::RemoveEffort { key: EffortKey::Effort, from: "minimal".into() }
        ]
    );
}

/// The fake OpenAI server refuses what OpenAI's pages say it refuses (see `modelRules`), so the request the app
/// sends is proven against it.
#[tokio::test]
async fn the_fake_openai_server_takes_what_the_app_sends_and_refuses_the_raw_request() {
    use crate::conversations::channels::fake_http::{FakeResponse, FakeServer};
    use graphrt_llm::openai::{OpenAiConfig, OpenAiModel};

    let server = FakeServer::start(|request| {
        let body = request.json();
        if let Some(problem) = crate::model_rules::fake_openai_refusal(&body) {
            return FakeResponse::json(400, &json!({"error": {"message": problem, "type": "invalid_request_error"}}));
        }
        let chunk = json!({"choices": [{"index": 0, "delta": {"content": "ok"}, "finish_reason": "stop"}]});
        FakeResponse::bytes(200, "text/event-stream", format!("data: {chunk}\n\ndata: [DONE]\n\n").into_bytes())
    })
    .await;
    let raw: Arc<dyn ChatModel> =
        Arc::new(OpenAiModel::new(OpenAiConfig::new(server.base_url.clone(), Some("sk-fake".into()))).unwrap());
    let fitted = RuleFittedModel::around("openai", raw.clone());
    let plan = || request("gpt-6-luna").with_temperature(0.2);
    assert!(raw.chat(plan()).await.is_err(), "OpenAI refuses a temperature while gpt-6-luna reasons");
    assert!(fitted.chat(plan()).await.is_ok());
    let tool_step = || request("gpt-5.4-mini").with_tools(vec![tool()]).with_extra("reasoning_effort", json!("low"));
    assert!(raw.chat(tool_step()).await.is_err());
    assert!(fitted.chat(tool_step()).await.is_ok());
}

#[test]
fn deepseek_flash_with_tools_asks_without_thinking_and_without_tools_keeps_it() {
    let off = json!({"type": "disabled"});
    // With tools (a forced one too) thinking goes off, and a reasoning level that would ask for it goes.
    let with_tools = request("deepseek-flash").with_tools(vec![tool()]).with_extra("reasoning_effort", json!("high"));
    let sent = fit_request("deepseek", with_tools);
    assert_eq!(sent.extra["thinking"], off);
    assert!(sent.extra.get("reasoning_effort").is_none());
    let forced = request("deepseek-v4-pro").with_tools(vec![tool()]).with_tool_choice(ToolChoice::Required);
    let sent = fit_request("deepseek", forced);
    assert_eq!((&sent.extra["thinking"], sent.tool_choice), (&off, Some(ToolChoice::Required)));
    // Without tools the step thinks as DeepSeek does by default; one that already has thinking off is left alone.
    assert!(fit_request("deepseek", request("deepseek-flash").with_temperature(0.2)).extra.is_empty());
    let none = request("deepseek-flash").with_tools(vec![tool()]).with_extra("reasoning_effort", json!("none"));
    assert_eq!(fit_request("deepseek", none).extra.get("thinking"), None);
    // The same names elsewhere (an own server, the router) are not DeepSeek's.
    assert!(fit_request("openai", request("deepseek-flash").with_tools(vec![tool()])).extra.is_empty());
}

#[test]
fn the_app_own_requests_to_deepseek_flash_ask_without_thinking() {
    let sent = fit_app_request("deepseek", request("deepseek-flash").with_max_tokens(200));
    assert_eq!(sent.extra["thinking"], json!({"type": "disabled"}));
    // A request that sets its own thinking or level keeps it; other providers are not touched.
    let own = request("deepseek-flash").with_extra("reasoning_effort", json!("high"));
    assert!(fit_app_request("deepseek", own).extra.get("thinking").is_none());
    assert!(fit_app_request("openai", request("gpt-5.4-mini")).extra.is_empty());
    assert!(fit_app_request("anthropic", request("claude-haiku-5-5")).extra.is_empty());
    assert_eq!(app_thinking_off("deepseek", "deepseek-v4-pro"), Some(("thinking", json!({"type": "disabled"}))));
    assert_eq!(app_thinking_off("graphrt", "deepseek-flash"), None);
}

#[test]
fn the_fake_deepseek_refuses_what_deepseek_pages_say() {
    for retired in FAKE_DEEPSEEK_RETIRED {
        let (status, body) = fake_deepseek_refusal(&json!({"model": retired})).expect("retired");
        assert_eq!((status, &body["error"]["message"]), (400, &json!("Model Not Exist")));
    }
    let tools = json!([{"type": "function", "function": {"name": "lookup"}}]);
    let forced = json!({"model": "deepseek-flash", "tools": tools, "tool_choice": "required"});
    assert!(fake_deepseek_refusal(&forced).is_some());
    let second_turn = json!({"model": "deepseek-flash", "tools": tools, "messages": [
        {"role": "user", "content": "q"},
        {"role": "assistant", "content": null, "tool_calls": [{"id": "c1"}]},
        {"role": "tool", "tool_call_id": "c1", "content": "r"}
    ]});
    assert!(fake_deepseek_refusal(&second_turn).is_some(), "no reasoning_content sent back");
    let mut off = second_turn.clone();
    off["thinking"] = json!({"type": "disabled"});
    assert!(fake_deepseek_refusal(&off).is_none());
    assert!(fake_deepseek_refusal(&json!({"model": "deepseek-flash", "temperature": 0.2})).is_none());
}

#[test]
fn deepseek_gets_json_object_with_the_schema_in_the_prompt_and_openai_never_gets_thinking() {
    let schema = json!({"type": "object", "properties": {"city": {"type": "string"}}});
    let asked = request("deepseek-v4-flash-vision-exp").with_response_format(ResponseFormat::JsonSchema {
        name: "structured_output".into(),
        schema: schema.clone(),
        strict: false,
    });
    let sent = fit_request("deepseek", asked);
    assert_eq!(sent.response_format, Some(ResponseFormat::JsonObject));
    let text = sent.messages.last().unwrap().text();
    assert!(text.starts_with("Hi\n\n") && text.contains("JSON") && text.contains("\"city\""), "{text}");
    assert_eq!(sent.messages.len(), 1, "the note goes into the last user message");
    // Other providers keep their schema.
    let openai = request("gpt-5.4-mini").with_response_format(ResponseFormat::JsonSchema {
        name: "s".into(),
        schema,
        strict: false,
    });
    assert!(matches!(fit_request("openai", openai).response_format, Some(ResponseFormat::JsonSchema { .. })));
    // A DeepSeek step's `thinking` sent on to an OpenAI backup is left out, for any OpenAI model.
    for model in ["gpt-5.4-mini", "gpt-4.1-nano", "my-fine-tune"] {
        let backup = request(model).with_extra("thinking", json!({"type": "disabled"}));
        assert!(fit_request("openai", backup).extra.get("thinking").is_none(), "{model}");
    }
}

#[test]
fn azure_openai_never_gets_thinking_and_nothing_else_changes() {
    let backup = request("my-gpt-deployment").with_extra("thinking", json!({"type": "disabled"})).with_temperature(0.3);
    let sent = fit_request("azure-openai", backup);
    assert!(sent.extra.get("thinking").is_none());
    assert_eq!(sent.temperature, Some(0.3));
}
