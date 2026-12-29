//! How much the builder asks its model to reason before it writes a draft or a repair.
//!
//! One setting for every provider: `reasoning_effort` in `reply_limits.yaml` (`low`, `medium`, `high`; empty asks
//! nothing), or the environment variable [`ENV`] when it is set. Each provider is told in its own words
//! ([`param`]); a provider or a model that has no such setting is not sent anything, because an unknown field is
//! refused (400) and the build would fail on it.
//!
//! Round 21 is why: at the models' own defaults the reasoning took 83 to 118 s before the first word of a repair
//! and used up the whole output limit twice (the reasoning counts in `max_tokens`), and the model of the first
//! draft had not answered at the router's 120 s.

use graphrt_llm::ChatRequest;
use serde_json::{json, Value};

use super::ModelChoice;
use crate::credentials::ModelProvider;

/// Set to `low`, `medium` or `high` to use that instead of `reply_limits.yaml`; to `default` (or `off`, or empty)
/// to ask nothing.
pub(super) const ENV: &str = "GRAPHRT_BUILDER_REASONING_EFFORT";

/// How much reasoning is asked for.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Effort {
    Low,
    Medium,
    High,
}

impl Effort {
    fn as_str(self) -> &'static str {
        match self {
            Self::Low => "low",
            Self::Medium => "medium",
            Self::High => "high",
        }
    }

    /// `low`, `medium` or `high`, whatever the case and the spaces around it. Anything else (empty, `default`,
    /// `off`, a typo) is no effort: nothing is asked, which is what every provider accepts.
    fn parse(text: &str) -> Option<Self> {
        match text.trim().to_ascii_lowercase().as_str() {
            "low" => Some(Self::Low),
            "medium" => Some(Self::Medium),
            "high" => Some(Self::High),
            _ => None,
        }
    }
}

/// The effort to ask for: the environment's when it is set (even to nothing: that switches it off), else the
/// file's.
fn chosen(from_env: Option<&str>, from_file: &str) -> Option<Effort> {
    Effort::parse(from_env.unwrap_or(from_file))
}

/// The effort the builder asks for now.
pub(super) fn configured() -> Option<Effort> {
    let from_env = std::env::var(ENV).ok();
    let effort = chosen(from_env.as_deref(), super::reply_limits::reasoning_effort_setting());
    if let (Some(text), None) = (&from_env, effort) {
        let text = text.trim();
        if !text.is_empty() && !["default", "off", "none"].contains(&text.to_ascii_lowercase().as_str()) {
            log::warn!("{ENV} is not low, medium or high: no reasoning effort is asked");
        }
    }
    effort
}

/// OpenAI's models that reason (the others refuse the field).
fn openai_reasons(model: &str) -> bool {
    ["o1", "o3", "o4", "gpt-5", "gpt-6"].iter().any(|prefix| model.starts_with(prefix))
}

/// Claude models that take `output_config.effort`: Opus from 4.5, Sonnet from 4.6, Haiku from 5, Fable and Mythos.
/// A name is `claude-<family>-<major>[-<minor>][-<date>]`; the Claude 3 names start with the number and are too old.
fn claude_takes_effort(model: &str) -> bool {
    let mut parts = model.strip_prefix("claude-").unwrap_or(model).split('-');
    let family = parts.next().unwrap_or("");
    let Some(major) = parts.next().and_then(|part| part.parse::<u32>().ok()) else {
        return false;
    };
    // A date (`20250514`) right after the major means there is no minor.
    let minor = parts.next().filter(|part| part.len() <= 2).and_then(|part| part.parse::<u32>().ok()).unwrap_or(0);
    match family {
        "fable" | "mythos" => true,
        "opus" => (major, minor) >= (4, 5),
        "sonnet" => (major, minor) >= (4, 6),
        "haiku" => major >= 5,
        _ => false,
    }
}

/// The body parameter that asks `choice`'s provider for `effort`, in that provider's words; `None` where the
/// provider or the model has no such setting (or none we know it accepts).
///
/// | Provider | Parameter |
/// | --- | --- |
/// | Graphrt Credit | `reasoning_effort`: the router tells whichever model answers, in its words |
/// | OpenAI, Azure OpenAI | `reasoning_effort`, for the models that reason (`o1`, `o3`, `o4`, `gpt-5*`, `gpt-6*`) |
/// | Anthropic | `output_config.effort`, for the models that know it |
/// | Gemini | `thinkingConfig.thinkingLevel`, for Gemini 3 |
/// | the others (Bedrock, DeepSeek, Ollama, the command line programs) | nothing |
pub(super) fn param(choice: &ModelChoice, effort: Effort) -> Option<(&'static str, Value)> {
    let word = effort.as_str();
    let model = choice.name.as_str();
    match choice.provider {
        ModelProvider::Graphrt => Some(("reasoning_effort", json!(word))),
        ModelProvider::Openai | ModelProvider::AzureOpenai if openai_reasons(model) => {
            Some(("reasoning_effort", json!(word)))
        }
        ModelProvider::Anthropic if claude_takes_effort(model) => Some(("output_config", json!({ "effort": word }))),
        ModelProvider::Gemini if model.starts_with("gemini-3") => {
            Some(("thinkingConfig", json!({ "thinkingLevel": word })))
        }
        _ => None,
    }
}

/// `request` with the configured effort for `choice`'s provider, or as it is when there is none to send.
pub(super) fn apply(request: ChatRequest, choice: &ModelChoice) -> ChatRequest {
    with_effort(request, choice, configured())
}

fn with_effort(request: ChatRequest, choice: &ModelChoice, effort: Option<Effort>) -> ChatRequest {
    // OpenAI takes tools in Chat Completions on some models (gpt-6-luna) only without reasoning.
    if !request.tools.is_empty()
        && crate::model_lifecycle::tools_only_without_reasoning(choice.provider.registry_name(), &choice.name)
    {
        return request.with_extra("reasoning_effort", json!("none"));
    }
    match effort.and_then(|effort| param(choice, effort)) {
        Some((name, value)) => request.with_extra(name, value),
        None => request,
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    fn choice(provider: ModelProvider, name: &str) -> ModelChoice {
        ModelChoice { provider, name: name.into() }
    }

    fn sent(provider: ModelProvider, name: &str, effort: Option<Effort>) -> serde_json::Map<String, Value> {
        with_effort(ChatRequest::new(name, Vec::new()), &choice(provider, name), effort).extra
    }

    #[test]
    fn the_file_asks_for_low_and_the_environment_wins_when_it_is_set() {
        assert_eq!(
            Effort::parse(crate::agent_builder::reply_limits::reasoning_effort_setting()),
            Some(Effort::Low),
            "the default of the round that measures it"
        );
        assert_eq!(chosen(None, "low"), Some(Effort::Low));
        assert_eq!(chosen(Some("high"), "low"), Some(Effort::High));
        assert_eq!(chosen(Some(" Medium "), "low"), Some(Effort::Medium));
        // Set to nothing, or to a word that is not a level: nothing is asked, the model's default applies.
        for off in ["", "default", "off", "none", "lwo"] {
            assert_eq!(chosen(Some(off), "low"), None, "{off:?}");
        }
        assert_eq!(chosen(None, ""), None);
    }

    #[test]
    fn every_provider_is_told_in_its_own_words() {
        let low = Some(Effort::Low);
        // The router takes the OpenAI name for every model behind it.
        assert_eq!(sent(ModelProvider::Graphrt, "graphrt-auto", low)["reasoning_effort"], "low");
        assert_eq!(sent(ModelProvider::Openai, "gpt-5.4-mini", low)["reasoning_effort"], "low");
        assert_eq!(sent(ModelProvider::AzureOpenai, "gpt-5.4-mini", Some(Effort::High))["reasoning_effort"], "high");
        assert_eq!(sent(ModelProvider::Anthropic, "claude-opus-5-5", low)["output_config"], json!({"effort": "low"}));
        assert_eq!(
            sent(ModelProvider::Anthropic, "claude-sonnet-5-5", Some(Effort::Medium))["output_config"],
            json!({"effort": "medium"})
        );
        assert_eq!(
            sent(ModelProvider::Gemini, "gemini-3.1-pro-preview", low)["thinkingConfig"],
            json!({"thinkingLevel": "low"})
        );
    }

    #[test]
    fn a_model_or_provider_without_the_setting_is_sent_nothing() {
        let low = Some(Effort::Low);
        for (provider, name) in [
            (ModelProvider::Openai, "gpt-4o-mini"),
            (ModelProvider::AzureOpenai, "my-deployment"),
            (ModelProvider::Anthropic, "claude-haiku-4-5"),
            (ModelProvider::Anthropic, "claude-sonnet-4-5-20250929"),
            (ModelProvider::Anthropic, "claude-opus-4-20250514"),
            (ModelProvider::Anthropic, "claude-3-5-sonnet-20241022"),
            (ModelProvider::Gemini, "gemini-2.5-flash"),
            (ModelProvider::Bedrock, "anthropic.claude-opus-5-5"),
            (ModelProvider::Deepseek, "deepseek-flash"),
            (ModelProvider::Ollama, "llama3"),
            (ModelProvider::ClaudeCodeCli, "claude-opus-5-5"),
        ] {
            assert!(sent(provider, name, low).is_empty(), "{provider:?} {name}");
        }
        // No effort configured: no provider is sent anything.
        assert!(sent(ModelProvider::Graphrt, "graphrt-auto", None).is_empty());
        assert!(sent(ModelProvider::Anthropic, "claude-opus-5-5", None).is_empty());
    }

    #[test]
    fn gpt_6_luna_reasons_and_takes_tools_only_without_reasoning() {
        assert_eq!(sent(ModelProvider::Openai, "gpt-6-luna", Some(Effort::Low))["reasoning_effort"], "low");
        let tool = graphrt_core::tool::ToolSpec::new("lookup", "Looks something up", json!({"type": "object"}));
        let with_tools = |name: &str, effort| {
            let request = ChatRequest::new(name, Vec::new()).with_tools(vec![tool.clone()]);
            with_effort(request, &choice(ModelProvider::Openai, name), effort).extra
        };
        assert_eq!(with_tools("gpt-6-luna", Some(Effort::Low))["reasoning_effort"], "none");
        assert_eq!(with_tools("gpt-6-luna", None)["reasoning_effort"], "none", "OpenAI's own default refuses tools");
        assert_eq!(
            with_tools("gpt-5.4-mini", Some(Effort::Low))["reasoning_effort"],
            "none",
            "from GPT-5.4 on, tools only without reasoning"
        );
    }

    /// The builder's request as the fake OpenAI server takes it: tools on gpt-6-luna only without reasoning.
    #[tokio::test]
    async fn the_fake_openai_takes_a_gpt_6_luna_request_with_tools_only_as_the_app_sends_it() {
        use crate::conversations::channels::fake_http::{FakeResponse, FakeServer};
        use graphrt_llm::openai::{OpenAiConfig, OpenAiModel};
        use graphrt_llm::{ChatModel, Message};

        let server = FakeServer::start(|request| {
            let body = request.json();
            if body["tools"].as_array().is_some_and(|tools| !tools.is_empty()) && body["reasoning_effort"] != "none" {
                return FakeResponse::json(400, &json!({"error": {"message": "Function tools with reasoning_effort are not supported for gpt-6-luna in /v1/chat/completions.", "code": "unsupported_parameter"}}));
            }
            let chunk = json!({"choices": [{"index": 0, "delta": {"content": "ok"}, "finish_reason": "stop"}]});
            FakeResponse::bytes(200, "text/event-stream", format!("data: {chunk}\n\ndata: [DONE]\n\n").into_bytes())
        })
        .await;
        let model = OpenAiModel::new(OpenAiConfig::new(server.base_url.clone(), Some("sk-fake".into()))).unwrap();
        let luna = choice(ModelProvider::Openai, "gpt-6-luna");
        let tool = graphrt_core::tool::ToolSpec::new("lookup", "Looks something up", json!({"type": "object"}));
        let asked = || ChatRequest::new("gpt-6-luna", vec![Message::user("Hi")]).with_tools(vec![tool.clone()]);

        assert!(
            model.chat(asked().with_extra("reasoning_effort", json!("low"))).await.is_err(),
            "refused as OpenAI does"
        );
        assert!(model.chat(with_effort(asked(), &luna, Some(Effort::Low))).await.is_ok());
        // Without tools the builder's own effort goes as it is.
        let plain = with_effort(ChatRequest::new("gpt-6-luna", vec![Message::user("Hi")]), &luna, Some(Effort::Low));
        assert!(model.chat(plain).await.is_ok());
        let sent: Vec<_> = server.requests().iter().map(|request| request.json()["reasoning_effort"].clone()).collect();
        assert_eq!(sent, [json!("low"), json!("none"), json!("low")]);
    }

    #[test]
    fn claude_models_that_know_the_field() {
        for model in
            ["claude-opus-5-5", "claude-opus-4-5-20251101", "claude-sonnet-4-6", "claude-haiku-5-5", "claude-fable-5-2"]
        {
            assert!(claude_takes_effort(model), "{model}");
        }
        for model in ["claude-opus-4-1", "claude-sonnet-4-5", "claude-haiku-4-5", "claude-2.1"] {
            assert!(!claude_takes_effort(model), "{model}");
        }
    }
}
