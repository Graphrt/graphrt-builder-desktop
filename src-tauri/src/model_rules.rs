//! What a model refuses, applied before it can refuse it.
//!
//! The rules come from the vendors' own pages and live in `src/lib/modelLifecycle.json` (`modelRules`, each with
//! the page it was read from; see [`crate::model_lifecycle::rule_for`]). One function, [`decide`], says what has to
//! change for a model: sampling settings it refuses, a thinking budget it refuses, a forced tool call it refuses,
//! thinking turned off where it cannot be, a reasoning effort it does not know, tools that need
//! `reasoning_effort: none` or thinking off. A prompt that ends with an assistant message (a prefill) is refused by some models
//! and cannot be fitted: it is only named. It is applied in three places:
//!
//! - every request to OpenAI, Anthropic, Gemini or DeepSeek with the person's own key on this computer
//!   ([`RuleFittedModel`], wrapped around each of them in the model registry), so the builder, its plan, the
//!   quality judges, a run and a backup model all get it, whatever wrote the request;
//! - the one-click switch off a closing model, whose dialog lists every change (`agent_graph::closing_models`);
//! - the copy of an agent that goes online, whose check lists every change (`agent_graph::model_fit`).
//!
//! A saved document is never fitted: it stays as the person or the builder wrote it.
//!
//! The app's own requests (the builder, the checks, the judges) also ask a model that thinks by default without
//! thinking where its rule says so ([`AppRequestModel`], [`app_thinking_off`]): they were written for DeepSeek's
//! `deepseek-chat`, which did not think.
//!
//! Nothing here changes which model is used: only settings the model would answer with a 400.

use std::sync::Arc;

use futures::future::BoxFuture;
use graphrt_llm::{
    ChatModel, ChatRequest, ChatStream, ContentPart, LlmError, Message, ResponseFormat, Role, ToolChoice,
};
use serde::Serialize;
use serde_json::{json, Value as Json};

use crate::model_lifecycle::{self, ModelRule};

/// Where a reasoning effort is set: `reasoning_effort` (OpenAI's own field, sent as is) or graphrt's `effort`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum EffortKey {
    ReasoningEffort,
    Effort,
}

impl EffortKey {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::ReasoningEffort => "reasoning_effort",
            Self::Effort => "effort",
        }
    }
}

/// The settings of one call that a rule can be about.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Settings {
    pub temperature: bool,
    pub top_p: bool,
    pub top_k: bool,
    /// `thinking: {type: enabled, budget_tokens}`.
    pub thinking_budget: bool,
    /// `thinking: {type: disabled}`.
    pub thinking_off: bool,
    /// The call forces a tool (`tool_choice` `tool` or `any`; an extractor step in its default mode).
    pub forced_tool: bool,
    pub reasoning_effort: Option<String>,
    pub effort: Option<String>,
    /// The call offers tools.
    pub sends_tools: bool,
    /// The messages end with an assistant message (a prefill).
    pub ends_with_assistant: bool,
    /// The call asks for an answer of a JSON schema (`response_format` `json_schema`, a step's `structured_output`).
    pub json_schema: bool,
}

/// One change a rule asks for.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(tag = "fix", rename_all = "camelCase")]
pub enum Fix {
    /// Leave out `temperature`, `top_p` or `top_k`.
    RemoveSampling { setting: String },
    /// Leave out the thinking budget.
    RemoveThinkingBudget,
    /// Leave out `thinking: {type: disabled}`: the model always may think.
    RemoveThinkingOff,
    /// Do not force a tool call (an extractor step reads the answer from text instead).
    NoForcedTool,
    /// Set an effort the model takes. `tools`: set to `none` because the call sends tools, which the model takes only
    /// without reasoning (else for a level it does not know, or to keep a temperature).
    SetEffort { key: EffortKey, from: Option<String>, to: String, tools: bool },
    /// Leave out an effort the model does not know.
    RemoveEffort { key: EffortKey, from: String },
    /// The model refuses a prompt that ends with an assistant message. Nothing here can change the prompt: the
    /// one-click switch leaves such a step on its model, and an online copy is told.
    EndsWithAssistant,
    /// Only said, by the one-click switch: the new model thinks by default, and its thinking counts in the step's
    /// output limit, which stays as it is.
    ThinkingCountsInMaxTokens { max_tokens: u64 },
    /// Turn thinking off (`thinking: {type: disabled}`, a reasoning level is left out). `tools`: because the call
    /// sends tools, which the model takes here only without thinking; else the one-click switch keeps a step that
    /// moves from the model's mode without thinking (`deepseek-chat`) as it was.
    TurnThinkingOff { tools: bool },
    /// The model takes no JSON schema as `response_format`: on this computer the request asks for `json_object` and
    /// the schema goes into the prompt (the runtime still checks the answer against the schema). A saved step cannot
    /// be changed for it, so the switch and the online check only say it.
    JsonSchemaAsJsonObject,
    /// Only said, by the one-click switch: a backup moved from the model's mode without thinking now thinks, and a
    /// backup has no settings of its own to turn it off.
    BackupThinks,
}

impl Fix {
    /// Whether applying it changes a setting (the last two are only said).
    pub fn changes_a_setting(&self) -> bool {
        !matches!(
            self,
            Self::EndsWithAssistant
                | Self::ThinkingCountsInMaxTokens { .. }
                | Self::JsonSchemaAsJsonObject
                | Self::BackupThinks
        )
    }
}

fn accepts(rule: &ModelRule, effort: &str) -> bool {
    rule.reasoning_efforts.iter().any(|known| known == effort)
}

/// What `rule` asks to change in `settings`. Empty when the model takes them as they are.
pub fn decide(rule: &ModelRule, settings: &Settings) -> Vec<Fix> {
    let mut fixes = Vec::new();
    let mut sampling =
        vec![("temperature", settings.temperature), ("top_p", settings.top_p), ("top_k", settings.top_k)];
    for (name, present) in &mut sampling {
        if *present && rule.refuses_sampling.iter().any(|refused| refused == name) {
            fixes.push(Fix::RemoveSampling { setting: (*name).to_owned() });
            *present = false;
        }
    }
    if settings.thinking_budget && rule.refuses_thinking_budget {
        fixes.push(Fix::RemoveThinkingBudget);
    }
    if settings.thinking_off && rule.refuses_thinking_off {
        fixes.push(Fix::RemoveThinkingOff);
    }
    if settings.ends_with_assistant && rule.refuses_prefill {
        fixes.push(Fix::EndsWithAssistant);
    }
    let mut sends_tools = settings.sends_tools;
    if settings.forced_tool && rule.refuses_forced_tool {
        fixes.push(Fix::NoForcedTool);
    }
    if settings.json_schema && rule.refuses_json_schema {
        fixes.push(Fix::JsonSchemaAsJsonObject);
    }
    if sends_tools && rule.tools_need_thinking_off && !thinking_is_off(settings) {
        fixes.push(Fix::TurnThinkingOff { tools: true });
    }
    if rule.reasoning_efforts.is_empty() {
        return fixes;
    }
    // The effort the request sets, after unknown values are mapped (`minimal` is `low` where `low` exists).
    let mut set: Vec<(EffortKey, Option<String>)> = Vec::new();
    for (key, value) in
        [(EffortKey::ReasoningEffort, &settings.reasoning_effort), (EffortKey::Effort, &settings.effort)]
    {
        let Some(value) = value.as_deref().map(str::trim).filter(|value| !value.is_empty()) else { continue };
        let value = value.to_ascii_lowercase();
        if accepts(rule, &value) {
            set.push((key, Some(value)));
        } else if value == "minimal" && accepts(rule, "low") {
            fixes.push(Fix::SetEffort { key, from: Some(value), to: "low".into(), tools: false });
            set.push((key, Some("low".into())));
        } else {
            fixes.push(Fix::RemoveEffort { key, from: value });
        }
    }
    // `reasoning_effort` wins over `effort` when both are set, as in graphrt's OpenAI client.
    let explicit = set
        .iter()
        .find(|(key, _)| *key == EffortKey::ReasoningEffort)
        .or_else(|| set.first())
        .and_then(|(_, v)| v.clone());
    let effective = explicit.clone().or_else(|| rule.default_effort.clone()).unwrap_or_else(|| "none".into());
    let set_none = |fixes: &mut Vec<Fix>, tools: bool| {
        let from = settings.reasoning_effort.clone();
        fixes.retain(|fix| {
            !matches!(
                fix,
                Fix::SetEffort { key: EffortKey::ReasoningEffort, .. }
                    | Fix::RemoveEffort { key: EffortKey::ReasoningEffort, .. }
            )
        });
        fixes.push(Fix::SetEffort { key: EffortKey::ReasoningEffort, from, to: "none".into(), tools });
        if set.iter().any(|(key, value)| *key == EffortKey::Effort && value.is_some()) {
            fixes.retain(|fix| !matches!(fix, Fix::SetEffort { key: EffortKey::Effort, .. }));
            fixes.push(Fix::RemoveEffort { key: EffortKey::Effort, from: settings.effort.clone().unwrap_or_default() });
        }
    };
    if settings.forced_tool && rule.refuses_forced_tool {
        // An extractor that reads text sends no tool.
        sends_tools = false;
    }
    if sends_tools && rule.tools_need_no_reasoning && effective != "none" {
        set_none(&mut fixes, true);
        return fixes;
    }
    let sampling_left: Vec<&str> =
        sampling.iter().filter(|(name, present)| *present && *name != "top_k").map(|(name, _)| *name).collect();
    if rule.sampling_only_without_reasoning && !sampling_left.is_empty() && effective != "none" {
        if explicit.is_some() {
            // The person asked for reasoning: the sampling settings go.
            for name in sampling_left {
                fixes.push(Fix::RemoveSampling { setting: name.to_owned() });
            }
        } else {
            // The model reasons only by its default: asking for none keeps the person's sampling settings.
            set_none(&mut fixes, false);
        }
    }
    fixes
}

/// The settings already ask for no thinking: `thinking: {type: disabled}` or `reasoning_effort: none`.
fn thinking_is_off(settings: &Settings) -> bool {
    settings.thinking_off || settings.reasoning_effort.as_deref().map(str::trim) == Some("none")
}

/// The `thinking` value that turns thinking off.
pub fn thinking_disabled() -> Json {
    json!({"type": "disabled"})
}

fn text_of(value: Option<&Json>) -> Option<String> {
    value.and_then(Json::as_str).map(str::to_owned)
}

/// The settings of `request`.
pub fn request_settings(request: &ChatRequest) -> Settings {
    Settings {
        temperature: request.temperature.is_some(),
        top_p: request.top_p.is_some(),
        top_k: request.extra.contains_key("top_k"),
        thinking_budget: request.extra.get("thinking").is_some_and(is_thinking_budget),
        thinking_off: request.extra.get("thinking").is_some_and(is_thinking_off),
        forced_tool: matches!(request.tool_choice, Some(ToolChoice::Tool(_) | ToolChoice::Required)),
        reasoning_effort: text_of(request.extra.get("reasoning_effort")),
        effort: request.effort.clone(),
        sends_tools: !request.tools.is_empty(),
        ends_with_assistant: request.messages.last().is_some_and(|message| message.role == Role::Assistant),
        json_schema: matches!(request.response_format, Some(ResponseFormat::JsonSchema { .. })),
    }
}

/// `thinking: {type: enabled, ...}` or one with a `budget_tokens`.
pub fn is_thinking_budget(value: &Json) -> bool {
    value.get("type").and_then(Json::as_str) == Some("enabled") || value.get("budget_tokens").is_some()
}

/// `thinking: {type: disabled}`.
pub fn is_thinking_off(value: &Json) -> bool {
    value.get("type").and_then(Json::as_str) == Some("disabled")
}

/// `request` as `provider` takes it on its model (see the module documentation).
pub fn fit_request(provider: &str, mut request: ChatRequest) -> ChatRequest {
    // `thinking` is no OpenAI or Azure OpenAI field (it comes from a DeepSeek step's settings, sent on to a backup).
    if provider == "openai" || provider == "azure-openai" {
        request.extra.remove("thinking");
    }
    let Some(rule) = model_lifecycle::rule_for(provider, &request.model) else { return request };
    for fix in decide(rule, &request_settings(&request)) {
        match fix {
            Fix::RemoveSampling { setting } => match setting.as_str() {
                "temperature" => request.temperature = None,
                "top_p" => request.top_p = None,
                other => {
                    request.extra.remove(other);
                }
            },
            Fix::RemoveThinkingBudget | Fix::RemoveThinkingOff => {
                request.extra.remove("thinking");
            }
            Fix::NoForcedTool => request.tool_choice = Some(ToolChoice::Auto),
            // The vendor answers it: nothing here may rewrite what the person asked the model.
            Fix::EndsWithAssistant | Fix::ThinkingCountsInMaxTokens { .. } | Fix::BackupThinks => {}
            Fix::JsonSchemaAsJsonObject => as_json_object(&mut request),
            Fix::SetEffort { key: EffortKey::ReasoningEffort, to, .. } => {
                request.extra.insert("reasoning_effort".into(), json!(to));
            }
            Fix::SetEffort { key: EffortKey::Effort, to, .. } => request.effort = Some(to),
            Fix::RemoveEffort { key: EffortKey::ReasoningEffort, .. } => {
                request.extra.remove("reasoning_effort");
            }
            Fix::RemoveEffort { key: EffortKey::Effort, .. } => request.effort = None,
            Fix::TurnThinkingOff { .. } => {
                request.extra.insert("thinking".into(), thinking_disabled());
                request.extra.remove("reasoning_effort");
                request.effort = None;
            }
        }
    }
    request
}

/// `request` asking for `json_object` instead of its JSON schema, with the schema in its last user message (the note of
/// the brief check's trial run, `brief_check.yaml` `run_model_json_note`).
fn as_json_object(request: &mut ChatRequest) {
    let Some(ResponseFormat::JsonSchema { schema, .. }) = request.response_format.take() else { return };
    request.response_format = Some(ResponseFormat::JsonObject);
    let note = crate::agent_builder::brief_check::run::json_note(&schema);
    let last_user_text = request.messages.last_mut().filter(|message| message.role == Role::User).and_then(|message| {
        message.content.iter_mut().rev().find_map(|part| match part {
            ContentPart::Text { text } => Some(text),
            _ => None,
        })
    });
    match last_user_text {
        Some(text) => *text = format!("{}\n\n{note}", text.trim_end()),
        None => request.messages.push(Message::user(note)),
    }
}

/// The completion parameter that turns thinking off for the app's own requests on `provider/model`, when its rule
/// says they ask without it (see [`AppRequestModel`]). For the app's own workflow documents (the judges).
pub fn app_thinking_off(provider: &str, model: &str) -> Option<(&'static str, Json)> {
    model_lifecycle::rule_for(provider, model)
        .filter(|rule| rule.app_requests_without_thinking)
        .map(|_| ("thinking", thinking_disabled()))
}

/// `request` of the app itself (not a step of an agent) as `provider` takes it: thinking off where the rule says the
/// app's requests ask without it, unless the request sets thinking or a reasoning level itself.
pub fn fit_app_request(provider: &str, mut request: ChatRequest) -> ChatRequest {
    let sets_its_own = request.extra.contains_key("thinking")
        || request.extra.contains_key("reasoning_effort")
        || request.effort.is_some();
    if let (false, Some((key, value))) = (sets_its_own, app_thinking_off(provider, &request.model)) {
        request.extra.insert(key.into(), value);
    }
    request
}

/// The model of the app's own requests (the builder, its checks, skills, heal): each request is fitted with
/// [`fit_app_request`] before the provider's rules ([`RuleFittedModel`]) apply.
#[derive(Debug)]
pub(crate) struct AppRequestModel {
    provider: String,
    inner: Arc<dyn ChatModel>,
}

impl AppRequestModel {
    pub(crate) fn around(provider: &str, inner: Arc<dyn ChatModel>) -> Arc<dyn ChatModel> {
        Arc::new(Self { provider: provider.to_owned(), inner })
    }
}

impl ChatModel for AppRequestModel {
    fn chat(&self, request: ChatRequest) -> BoxFuture<'_, Result<ChatStream, LlmError>> {
        self.inner.chat(fit_app_request(&self.provider, request))
    }

    fn default_max_tokens(&self) -> Option<u32> {
        self.inner.default_max_tokens()
    }

    fn param_dialect(&self) -> Option<graphrt_llm::params::ParamDialect> {
        self.inner.param_dialect()
    }
}

/// A provider's model whose requests are fitted to [`crate::model_lifecycle`]'s rules before they are sent.
#[derive(Debug)]
pub(crate) struct RuleFittedModel {
    provider: &'static str,
    inner: Arc<dyn ChatModel>,
}

impl RuleFittedModel {
    pub(crate) fn around(provider: &'static str, inner: Arc<dyn ChatModel>) -> Arc<dyn ChatModel> {
        Arc::new(Self { provider, inner })
    }
}

impl ChatModel for RuleFittedModel {
    fn chat(&self, request: ChatRequest) -> BoxFuture<'_, Result<ChatStream, LlmError>> {
        self.inner.chat(fit_request(self.provider, request))
    }

    fn default_max_tokens(&self) -> Option<u32> {
        self.inner.default_max_tokens()
    }

    fn param_dialect(&self) -> Option<graphrt_llm::params::ParamDialect> {
        self.inner.param_dialect()
    }
}

/// What OpenAI refuses in a Chat Completions body, written from its pages and not from `modelRules`, so the fake
/// servers of the tests check the app against the vendor and not against itself. `None` when it takes the body.
#[cfg(test)]
pub(crate) fn fake_openai_refusal(body: &Json) -> Option<String> {
    let model = body["model"].as_str().unwrap_or_default();
    let base = crate::model_lifecycle::base_model(model);
    let default_effort = match base.as_str() {
        "gpt-5.4" | "gpt-5.4-mini" | "gpt-5.4-nano" => "none",
        "gpt-5.5" | "gpt-5.6" | "gpt-5.6-sol" | "gpt-5.6-terra" | "gpt-5.6-luna" | "gpt-6-luna" | "gpt-6-sol" => {
            "medium"
        }
        _ => return None,
    };
    // The reasoning guide names sampling with reasoning for gpt-5.4 (and its page for gpt-5.4-mini), the GPT-6 guide
    // for GPT-6. No page says it for gpt-5.4-nano, gpt-5.5 or gpt-5.6, so neither the rules nor this server claim it.
    let sampling_refused = matches!(base.as_str(), "gpt-5.4" | "gpt-5.4-mini") || base.starts_with("gpt-6");
    let effort = body["reasoning_effort"].as_str().unwrap_or(default_effort);
    if effort == "minimal" {
        return Some(format!(
            "Unsupported value: 'reasoning_effort' does not support 'minimal' with this model ({model})."
        ));
    }
    let tools = body["tools"].as_array().is_some_and(|tools| !tools.is_empty());
    if tools && effort != "none" {
        return Some(format!(
            "Function tools with reasoning_effort are not supported for {model} in /v1/chat/completions."
        ));
    }
    if sampling_refused && (body.get("temperature").is_some() || body.get("top_p").is_some()) && effort != "none" {
        return Some(format!("Unsupported parameter: 'temperature' is not supported with reasoning on {model}."));
    }
    None
}

/// The names DeepSeek retired on 24 July 2026 (api-docs.deepseek.com/updates), written apart from the list.
#[cfg(test)]
pub(crate) const FAKE_DEEPSEEK_RETIRED: [&str; 2] = ["deepseek-chat", "deepseek-reasoner"];

/// What DeepSeek answers to a Chat Completions body, written from its pages, not from `modelRules`: `(status, body)`
/// of the refusal, `None` when it takes the body.
///
/// - A retired or unknown name: no page shows the answer. The error codes page has 400 (invalid format) and 422
///   (invalid parameters); the body here is the one DeepSeek's API is reported to give, `400 Model Not Exist`.
/// - Thinking (on unless `thinking: {type: disabled}` or `reasoning_effort: none`, guides/thinking_mode): a forced
///   tool (`tool_choice` `required` or a function) is a 400, and with `tools` every earlier assistant turn must carry
///   its `reasoning_content`, else a 400.
#[cfg(test)]
pub(crate) fn fake_deepseek_refusal(body: &Json) -> Option<(u16, Json)> {
    let model = body["model"].as_str().unwrap_or_default();
    let refused = |status: u16, message: &str| {
        Some((
            status,
            json!({"error": {"message": message, "type": "invalid_request_error", "param": null, "code": "invalid_request_error"}}),
        ))
    };
    if !["deepseek-flash", "deepseek-v4-pro", "deepseek-v4-flash", "deepseek-v4-flash-vision-exp"].contains(&model) {
        return refused(400, "Model Not Exist");
    }
    // create-chat-completion: response_format type must be one of text or json_object.
    if body["response_format"]["type"].as_str().is_some_and(|kind| !["text", "json_object"].contains(&kind)) {
        return refused(400, "This response_format type is unavailable now");
    }
    if !fake_deepseek_thinks(body) {
        return None;
    }
    if body["tool_choice"] == "required" || body["tool_choice"]["type"] == "function" {
        return refused(400, "tool_choice required or a named function is not supported in thinking mode");
    }
    let tools = body["tools"].as_array().is_some_and(|tools| !tools.is_empty());
    let messages = body["messages"].as_array().cloned().unwrap_or_default();
    let missing = messages
        .iter()
        .any(|message| message["role"] == "assistant" && message.get("reasoning_content").is_none_or(Json::is_null));
    if tools && missing {
        return refused(400, "The reasoning_content in the thinking mode must be passed back to the API.");
    }
    None
}

/// Whether DeepSeek thinks on this body (thinking is on by default, guides/thinking_mode).
#[cfg(test)]
pub(crate) fn fake_deepseek_thinks(body: &Json) -> bool {
    body["thinking"]["type"] != "disabled" && body["reasoning_effort"] != "none"
}

/// What Anthropic refuses in a Messages body (API version 2023-06-01), written from its pages, not from
/// `modelRules`. `None` when it takes the body.
#[cfg(test)]
pub(crate) fn fake_anthropic_refusal(body: &Json) -> Option<String> {
    let model = crate::model_lifecycle::base_model(body["model"].as_str().unwrap_or_default());
    let later = [
        "claude-opus-4-7",
        "claude-opus-4-8",
        "claude-opus-5",
        "claude-opus-5-5",
        "claude-opus-5-6",
        "claude-sonnet-5",
        "claude-sonnet-5-5",
        "claude-sonnet-5-6",
        "claude-haiku-5-5",
        "claude-fable-5",
        "claude-fable-5-1",
        "claude-fable-5-2",
        "claude-mythos-5",
        "claude-mythos-5-1",
        "claude-mythos-5-2",
    ];
    let no_forced_tool = [
        "claude-opus-5-5",
        "claude-opus-5-6",
        "claude-sonnet-5-5",
        "claude-sonnet-5-6",
        "claude-fable-5-1",
        "claude-fable-5-2",
        "claude-mythos-5-1",
        "claude-mythos-5-2",
    ];
    if body.get("temperature").is_some() && body.get("top_p").is_some() {
        return Some("`temperature` and `top_p` cannot both be specified for this model.".into());
    }
    if later.contains(&model.as_str()) {
        if body.get("temperature").and_then(Json::as_f64).is_some_and(|value| value != 1.0) {
            return Some("`temperature` is deprecated for this model.".into());
        }
        if body.get("top_p").and_then(Json::as_f64).is_some_and(|value| value != 0.99) || body.get("top_k").is_some() {
            return Some("`top_p` and `top_k` are not supported for this model.".into());
        }
        if body["thinking"]["type"] == "enabled" {
            return Some("thinking.type.enabled is not supported for this model. Use thinking.type.adaptive.".into());
        }
    }
    // Thinking types by model: "disabled" is a 400 on these.
    let always_think = [
        "claude-opus-5-5",
        "claude-opus-5-6",
        "claude-sonnet-5-5",
        "claude-sonnet-5-6",
        "claude-fable-5",
        "claude-fable-5-1",
        "claude-fable-5-2",
        "claude-mythos-5",
        "claude-mythos-5-1",
        "claude-mythos-5-2",
    ];
    if always_think.contains(&model.as_str()) && body["thinking"]["type"] == "disabled" {
        return Some("thinking.type.disabled is not supported for this model.".into());
    }
    // Prefilling: Claude 4.5 and earlier accept it, every later model answers 400.
    let refuses_prefill =
        later.contains(&model.as_str()) || ["claude-opus-4-6", "claude-sonnet-4-6"].contains(&model.as_str());
    let last_role = body["messages"].as_array().and_then(|messages| messages.last()).map(|message| &message["role"]);
    if refuses_prefill && last_role.is_some_and(|role| role == "assistant") {
        return Some("Prefilling assistant messages is not supported for this model.".into());
    }
    if no_forced_tool.contains(&model.as_str()) && matches!(body["tool_choice"]["type"].as_str(), Some("tool" | "any"))
    {
        return Some("tool_choice: type \"tool\" and \"any\" are not supported for this model.".into());
    }
    None
}

#[cfg(test)]
#[path = "model_rules_tests.rs"]
mod tests;
