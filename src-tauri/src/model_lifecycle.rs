//! Models their vendor shut down or will shut down soon, and the model the app recommends per provider.
//!
//! The facts live in one file the backend and the screens both read, `src/lib/modelLifecycle.json`:
//!
//! - `recommended`: the small model the app starts with on each key-based provider (OpenAI's is the default
//!   model of a person with only an OpenAI key, and the builder's model). Changing it is one line there.
//! - `closing`: models a vendor lists as shut down or shutting down, with the date and the model to move to
//!   (none written: the provider's recommended model). Only the vendors' own APIs: Azure OpenAI and Amazon
//!   Bedrock keep their own dates, and Graphrt Credit's router picks its models itself, so neither is listed.
//!   `answeredBy`: the vendor still answers the old name, with this model and at its price (Gemini).
//!   `thinkingOff`: the old name was the replacement's mode without thinking (DeepSeek's `deepseek-chat`), so the
//!   switch turns thinking off to keep the step as it was.
//! - `modelRules`: what a model refuses in a request (sampling settings, thinking settings, a forced tool, a
//!   prefill, a reasoning effort, tools with reasoning), each with the vendor page it was read from. They are
//!   applied by [`crate::model_rules`].
//!
//! A date is a calendar day: a model counts as closed from that day on (UTC). The day is always passed in
//! ([`today`] in the app), so tests never depend on the real date.

use std::collections::HashMap;
use std::sync::LazyLock;

use chrono::NaiveDate;
use serde::{Deserialize, Serialize};

/// The shared file. Read once; a test checks it parses, so a broken file never reaches a release.
const DATA: &str = include_str!("../../src/lib/modelLifecycle.json");

#[derive(Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase")]
struct Data {
    read_on: String,
    recommended: HashMap<String, String>,
    model_rules: Vec<ModelRule>,
    closing: Vec<Entry>,
}

/// What a vendor refuses on some of its models, read from its own pages (`sources`), applied by
/// [`crate::model_rules`] to every request and every saved step.
#[derive(Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct ModelRule {
    provider: String,
    names: Vec<String>,
    /// Sampling settings the model answers with a 400 (`temperature`, `top_p`, `top_k`).
    pub refuses_sampling: Vec<String>,
    /// The model answers `thinking: {type: enabled, budget_tokens}` with a 400.
    pub refuses_thinking_budget: bool,
    /// The model answers a forced tool call (`tool_choice` `tool` or `any`) with a 400.
    pub refuses_forced_tool: bool,
    /// The model answers `thinking: {type: disabled}` with a 400.
    pub refuses_thinking_off: bool,
    /// The model answers a prefill (messages that end with an assistant message) with a 400.
    pub refuses_prefill: bool,
    /// The model thinks without a `thinking` field, and its thinking counts in `max_tokens`.
    pub thinks_by_default: bool,
    /// The `reasoning_effort` values the model takes; empty when the rule says nothing about it.
    pub reasoning_efforts: Vec<String>,
    /// The effort the model uses when a request sets none.
    pub default_effort: Option<String>,
    /// Chat Completions takes tools only with `reasoning_effort: none`.
    pub tools_need_no_reasoning: bool,
    /// `temperature` and `top_p` are refused unless the effort is `none`.
    pub sampling_only_without_reasoning: bool,
    /// A request with tools goes with thinking off (`thinking: {type: disabled}`): in thinking mode the vendor wants
    /// the thinking of every earlier turn sent back, which graphrt does not do, and refuses a forced tool.
    pub tools_need_thinking_off: bool,
    /// The app's own requests (the builder, the checks, the judges) ask without thinking: they were written for a
    /// model that did not think, and the thinking would count in their small output limits.
    pub app_requests_without_thinking: bool,
    /// `response_format` takes no JSON schema, only `json_object`: the schema goes into the prompt.
    pub refuses_json_schema: bool,
    /// The vendor pages the rule was read from.
    sources: Vec<String>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct Entry {
    provider: String,
    names: Vec<String>,
    closes: NaiveDate,
    replacement: Option<String>,
    answered_by: Option<String>,
    #[serde(default)]
    thinking_off: bool,
}

fn parse(text: &str) -> Result<Data, serde_json::Error> {
    serde_json::from_str(text)
}

static PARSED: LazyLock<Data> = LazyLock::new(|| {
    parse(DATA).unwrap_or_else(|error| {
        log::error!("src/lib/modelLifecycle.json cannot be read, no model is recommended or known to close: {error}");
        Data::default()
    })
});

/// Today in UTC, the day the closing dates are compared with.
pub fn today() -> NaiveDate {
    chrono::Utc::now().date_naive()
}

/// The undated name of the list entry `provider/model` belongs to (`gpt-4o-mini` for `gpt-4o-mini-2024-07-18`), for
/// its price. `None` when the model is not on the list.
pub fn listed_base_name(provider: &str, model: &str) -> Option<&'static str> {
    let fine_tuned_base = model.trim().strip_prefix("ft:").and_then(|rest| rest.split(':').next());
    PARSED
        .closing
        .iter()
        .find(|entry| {
            entry.provider == provider.trim()
                && entry.names.iter().any(|listed| {
                    same_name(listed, model) || fine_tuned_base.is_some_and(|base| same_name(listed, base))
                })
        })
        .and_then(|entry| entry.names.first())
        .map(String::as_str)
}

/// Every model the app suggests: the recommended model of each provider and every replacement on the list.
pub fn suggested_models() -> Vec<(String, String)> {
    let mut models: Vec<(String, String)> =
        PARSED.recommended.iter().map(|(provider, name)| (provider.clone(), name.clone())).collect();
    for entry in &PARSED.closing {
        if let Some(replacement) = &entry.replacement {
            models.push((entry.provider.clone(), replacement.clone()));
        }
    }
    models.sort();
    models.dedup();
    models
}

/// Every name on the closing list, with its provider.
pub fn listed_names() -> impl Iterator<Item = (&'static str, &'static str)> {
    PARSED.closing.iter().flat_map(|entry| entry.names.iter().map(|name| (entry.provider.as_str(), name.as_str())))
}

/// The day the vendors' pages were read for the list.
pub fn read_on() -> &'static str {
    &PARSED.read_on
}

/// The model the app recommends on `provider` (`openai`, `anthropic`, `gemini`, `deepseek`), if any.
pub fn recommended(provider: &str) -> Option<&'static str> {
    PARSED.recommended.get(provider).map(String::as_str)
}

/// A model on the list, as it applies to one name.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Closing {
    pub provider: String,
    /// The name as the step or setting has it.
    pub model: String,
    /// The first day the vendor no longer serves the model (or answers it with another one).
    pub closes: NaiveDate,
    /// The model to move to, on the same provider.
    pub replacement: String,
    /// The vendor still answers the name, with this model and at its price.
    pub answered_by: Option<String>,
    /// The day given is the closing day or later.
    pub closed: bool,
    /// The old name was the replacement's mode without thinking: the switch turns thinking off.
    #[serde(skip)]
    pub thinking_off: bool,
}

fn same_name(listed: &str, name: &str) -> bool {
    listed.eq_ignore_ascii_case(name.trim())
}

/// `provider/model` when it is on the list, as of `today`. Names are compared without case and spaces around
/// them; a dated name counts only when the vendor lists it (`gpt-4o-mini-2024-07-18`).
pub fn closing(provider: &str, model: &str, today: NaiveDate) -> Option<Closing> {
    let provider = provider.trim();
    // A fine-tuned OpenAI model closes with its base model (OpenAI's deprecations page).
    let fine_tuned_base = model.trim().strip_prefix("ft:").and_then(|rest| rest.split(':').next());
    let entry = PARSED.closing.iter().find(|entry| {
        entry.provider == provider
            && entry
                .names
                .iter()
                .any(|listed| same_name(listed, model) || fine_tuned_base.is_some_and(|base| same_name(listed, base)))
    })?;
    let replacement = entry.replacement.as_deref().or_else(|| recommended(provider))?;
    Some(Closing {
        provider: provider.to_owned(),
        model: model.trim().to_owned(),
        closes: entry.closes,
        replacement: replacement.to_owned(),
        answered_by: entry.answered_by.clone(),
        closed: today >= entry.closes,
        thinking_off: entry.thinking_off,
    })
}

/// Whether `provider/model` takes tools in Chat Completions only with `reasoning_effort: none` (a dated name of
/// the model counts too: `gpt-6-luna-2026-05-18`).
pub fn tools_only_without_reasoning(provider: &str, model: &str) -> bool {
    rule_for(provider, model).is_some_and(|rule| rule.tools_need_no_reasoning)
}

/// The rule of `provider/model` (a dated or fine-tuned name counts as its base model), if the list has one.
pub fn rule_for(provider: &str, model: &str) -> Option<&'static ModelRule> {
    let base = base_model(model);
    PARSED.model_rules.iter().find(|rule| rule.provider == provider.trim() && rule.names.contains(&base))
}

/// The model a name stands for: lower case, without a date the vendor appends (`-2024-07-18`, `-20251101`) and,
/// for an OpenAI fine-tuned model (`ft:gpt-4o-mini-2024-07-18:acme::abc`), its base model, which closes with it.
pub fn base_model(model: &str) -> String {
    let mut name = model.trim().to_ascii_lowercase();
    if let Some(rest) = name.strip_prefix("ft:") {
        name = rest.split(':').next().unwrap_or_default().to_owned();
    }
    without_date(&name).to_owned()
}

/// `name` without a trailing `-YYYY-MM-DD` or `-YYYYMMDD`.
fn without_date(name: &str) -> &str {
    if let Some((head, tail)) = name.rsplit_once('-') {
        if tail.len() == 8 && tail.bytes().all(|byte| byte.is_ascii_digit()) && is_compact_date(tail) {
            return head;
        }
    }
    // Cut by characters, not bytes: a name may hold a non-breaking hyphen or another letter outside ASCII.
    if let Some((head, tail)) = name.len().checked_sub(11).and_then(|cut| name.split_at_checked(cut)) {
        if tail.strip_prefix('-').is_some_and(is_date) {
            return head;
        }
    }
    name
}

/// `2026-05-18`.
fn is_date(text: &str) -> bool {
    NaiveDate::parse_from_str(text, "%Y-%m-%d").is_ok()
}

/// `20251101`.
fn is_compact_date(text: &str) -> bool {
    NaiveDate::parse_from_str(text, "%Y%m%d").is_ok()
}

/// The vendor pages a rule was read from (for the test that every rule names one).
#[cfg(test)]
pub(crate) fn rule_sources() -> Vec<(String, usize)> {
    PARSED.model_rules.iter().map(|rule| (rule.names.join(","), rule.sources.len())).collect()
}

#[cfg(test)]
#[path = "model_lifecycle_tests.rs"]
mod tests;
