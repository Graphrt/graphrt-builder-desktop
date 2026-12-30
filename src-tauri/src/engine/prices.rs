//! Approximate list prices of the models people pick most, so an agent's "spending limit
//! per run" can be given in money (graphrt counts cost in millionths of a dollar here).
//!
//! graphrt ships no price list (prices change too often), so the app keeps this short one.
//! A paid model that is not listed has no price: with a money limit graphrt stops the run
//! with `price_missing` before that model is called (a token limit alone works), and the
//! spending card says its cost is not known ([`is_paid_provider`]). Models on this computer
//! (Ollama, local CLIs) cost nothing.

use std::sync::{PoisonError, RwLock};

use graphrt_llm::registry::Price;
use graphrt_llm::ModelRegistry;

/// The provider of Graphrt Credit, whose prices are the router's own (its price book), not this list.
pub const ROUTER_PROVIDER: &str = "graphrt";

/// The prices of Graphrt Credit models, as the router's price book gave them
/// (`crate::graphrt_credit::prices`): `(model, USD per million input tokens, per million output tokens)`.
static ROUTER_PRICES: RwLock<Vec<(String, f64, f64)>> = RwLock::new(Vec::new());

/// Keeps the router's prices of `prices` (a model given again replaces its earlier price).
pub fn remember_router_prices(prices: &[(String, f64, f64)]) {
    let mut known = ROUTER_PRICES.write().unwrap_or_else(PoisonError::into_inner);
    for (model, input, output) in prices {
        known.retain(|(known_model, _, _)| known_model != model);
        known.push((model.clone(), *input, *output));
    }
}

fn router_prices() -> Vec<(String, f64, f64)> {
    ROUTER_PRICES.read().unwrap_or_else(PoisonError::into_inner).clone()
}

/// `(provider, model, USD per million input tokens, USD per million output tokens)`: the standard (not batch)
/// rate of the vendors' price pages, read on 2026-12-29 (developers.openai.com/api/docs/pricing and each model's
/// page, docs.anthropic.com/en/docs/about-claude/pricing, ai.google.dev/gemini-api/docs/pricing). Models already
/// shut down keep their last price: past runs on them keep their cost, and a run with a money limit reaches the
/// vendor's refusal, which the app explains (`crate::model_lifecycle`), instead of stopping for a missing price.
/// A dated name (`gpt-4o-mini-2024-07-18`) costs what its model costs ([`priced_name`]).
const LIST_PRICES: &[(&str, &str, f64, f64)] = &[
    ("openai", "gpt-5.4-mini", 0.75, 4.50),
    ("openai", "gpt-5.4", 2.50, 15.00),
    ("openai", "gpt-6-luna", 0.10, 0.50),
    ("openai", "gpt-6.1-terra", 1.00, 5.00),
    ("openai", "gpt-6.2-sol", 2.00, 10.00),
    // Shut down on 2027-01-14: kept for the runs until then.
    ("openai", "gpt-4o-mini", 0.15, 0.60),
    ("openai", "gpt-4o", 2.50, 10.00),
    ("openai", "gpt-4.1", 2.00, 8.00),
    ("openai", "gpt-4.1-mini", 0.40, 1.60),
    // Shut down already: the last price, for past runs (OpenAI's pricing page before it took them out).
    ("openai", "gpt-4.1-nano", 0.10, 0.40),
    ("openai", "o4-mini", 1.10, 4.40),
    ("openai", "o3", 2.00, 8.00),
    ("openai", "gpt-5", 1.25, 10.00),
    ("openai", "gpt-5-mini", 0.25, 2.00),
    ("openai", "gpt-5-nano", 0.05, 0.40),
    ("anthropic", "claude-haiku-5-5", 0.10, 0.50),
    ("anthropic", "claude-sonnet-5-6", 2.00, 10.00),
    ("anthropic", "claude-sonnet-5-5", 2.00, 10.00),
    ("anthropic", "claude-opus-5-6", 4.00, 20.00),
    ("anthropic", "claude-opus-5-5", 4.00, 20.00),
    ("anthropic", "claude-opus-4-8", 5.00, 25.00),
    ("anthropic", "claude-fable-5-2", 8.00, 40.00),
    ("anthropic", "claude-haiku-4-5", 1.00, 5.00),
    // Retired on 2027-01-22: kept for the runs until then and after it for past runs.
    ("anthropic", "claude-opus-4-5", 5.00, 25.00),
    // Retired already: the last price, which Anthropic's pricing page still lists, for past runs.
    ("anthropic", "claude-sonnet-4-5", 3.00, 15.00),
    ("anthropic", "claude-opus-4-1", 15.00, 75.00),
    ("anthropic", "claude-opus-4-0", 15.00, 75.00),
    ("anthropic", "claude-sonnet-4-0", 3.00, 15.00),
    // The rate from 2027-01-01; the lower introductory one (0.75 / 3.75) ends on 2026-12-31.
    ("gemini", "gemini-3.8-flash", 1.50, 7.50),
    ("gemini", "gemini-3.6-flash", 1.50, 7.50),
    ("gemini", "gemini-3.5-flash-lite", 0.30, 2.50),
    ("gemini", "gemini-3.1-pro-preview", 2.00, 12.00),
    ("gemini", "gemini-4-carbon", 4.00, 20.00),
    // Since 2026-12-01 Google answers these names with gemini-3.5-flash-lite and gemini-3.8-flash and bills them so.
    ("gemini", "gemini-2.5-flash", 0.30, 2.50),
    ("gemini", "gemini-2.5-pro", 1.50, 7.50),
    // Since 2026-12-15 Google answers this name with gemini-4-carbon and bills it so.
    ("gemini", "gemini-4-argon", 4.00, 20.00),
    // Amazon Bedrock bills Claude at Anthropic's list price; the ids are its inference profiles
    // (`us.`, `eu.`, `global.`) and the plain model id. Bedrock keeps its own retirement dates.
    ("bedrock", "us.anthropic.claude-haiku-4-5-20251001-v1:0", 1.00, 5.00),
    ("bedrock", "eu.anthropic.claude-haiku-4-5-20251001-v1:0", 1.00, 5.00),
    ("bedrock", "global.anthropic.claude-haiku-4-5-20251001-v1:0", 1.00, 5.00),
    ("bedrock", "anthropic.claude-haiku-4-5-20251001-v1:0", 1.00, 5.00),
    ("bedrock", "us.anthropic.claude-sonnet-4-6", 3.00, 15.00),
    ("bedrock", "eu.anthropic.claude-sonnet-4-6", 3.00, 15.00),
    ("bedrock", "global.anthropic.claude-sonnet-4-6", 3.00, 15.00),
    ("bedrock", "anthropic.claude-sonnet-4-6", 3.00, 15.00),
];

/// Prices a model had until a day (exclusive), for runs started before it: `(provider, model, input, output, until)`.
/// Google bills gemini-2.5-pro as gemini-3.8-flash from 2026-12-01; a run before that cost the old rate.
const PRICE_HISTORY: &[(&str, &str, f64, f64, &str)] = &[("gemini", "gemini-2.5-pro", 1.25, 10.00, "2026-12-01")];

/// The name `provider/model` is priced under: the name itself, else the undated model of its closing list entry
/// (`claude-opus-4-5` for `claude-opus-4-5-20251101`), else the name without a date. A fine-tuned OpenAI model
/// (`ft:...`) has none: OpenAI bills it at its own rate, not its base model's.
fn priced_name(provider: &str, model: &str) -> Option<String> {
    let listed = |name: &str| LIST_PRICES.iter().any(|(p, m, _, _)| *p == provider && *m == name);
    if listed(model) {
        return Some(model.to_owned());
    }
    if model.trim().starts_with("ft:") {
        return None;
    }
    if let Some(base) = crate::model_lifecycle::listed_base_name(provider, model) {
        if listed(base) {
            return Some(base.to_owned());
        }
    }
    let base = crate::model_lifecycle::base_model(model);
    listed(&base).then_some(base)
}

/// Whether models of `provider` cost money: every provider except the models on this computer (Ollama and the
/// local CLIs, `*-cli`, which run on the person's own subscription). A paid model this list has no price for
/// (DeepSeek, an Azure OpenAI deployment, a provider the app does not know) has an unknown cost, never a free one.
/// Graphrt Credit ([`ROUTER_PROVIDER`]) bills the team's wallet at the router's prices, which this process knows
/// only for models it asked the router about (a run asks before it starts).
pub fn is_paid_provider(provider: &str) -> bool {
    let provider = provider.trim();
    !(provider == "ollama" || provider.ends_with("-cli"))
}

/// Gives `registry` the list prices of the known models.
pub(crate) fn add_list_prices(registry: &mut ModelRegistry) {
    let listed = LIST_PRICES
        .iter()
        .map(|(provider, model, input, output)| ((*provider).to_owned(), (*model).to_owned(), *input, *output));
    let router =
        router_prices().into_iter().map(|(model, input, output)| (ROUTER_PROVIDER.to_owned(), model, input, output));
    set_prices(registry, listed.chain(router));
}

fn set_prices(registry: &mut ModelRegistry, prices: impl Iterator<Item = (String, String, f64, f64)>) {
    for (provider, model, input, output) in prices {
        match Price::new(input, output) {
            Ok(price) => {
                registry.set_price(provider.clone(), model.clone(), price);
            }
            Err(error) => log::warn!("ignoring the price of {provider}/{model}: {error}"),
        }
    }
}

/// The price on `day` of every model `flows` name (each step's model, its backups, its memory and summary models),
/// under the exact name the document uses: `(provider, model, input, output)`. graphrt looks prices up by exact
/// name, so a dated name (`claude-haiku-4-5-20251001`) needs its own entry. This is the one answer for a run's
/// registry and an online copy's price file, and it says yes for exactly the names [`has_list_price`] does.
pub fn prices_of_flows(flows: &[&str], day: chrono::NaiveDate) -> Vec<(String, String, f64, f64)> {
    let mut prices: Vec<(String, String, f64, f64)> = Vec::new();
    for flow_yaml in flows {
        for (provider, model) in crate::agent_graph::closing_models::named_models(flow_yaml) {
            if prices.iter().any(|(p, m, _, _)| *p == provider && *m == model) {
                continue;
            }
            if let Some((input, output)) = list_price_on(&provider, &model, day) {
                prices.push((provider, model, input, output));
            }
        }
    }
    prices
}

/// Gives `registry` [`prices_of_flows`], for a run of those workflows on `day`.
pub(crate) fn add_prices_of_flows(registry: &mut ModelRegistry, flows: &[&str], day: chrono::NaiveDate) {
    set_prices(registry, prices_of_flows(flows, day).into_iter());
}

/// The list price of `provider/model`: `(USD per million input tokens, per million output tokens)`.
pub fn list_price(provider: &str, model: &str) -> Option<(f64, f64)> {
    if provider == ROUTER_PROVIDER {
        return router_prices()
            .into_iter()
            .find(|(known, _, _)| known == model)
            .map(|(_, input, output)| (input, output));
    }
    let name = priced_name(provider, model)?;
    LIST_PRICES
        .iter()
        .find(|(known_provider, known_model, _, _)| *known_provider == provider && *known_model == name)
        .map(|(_, _, input, output)| (*input, *output))
}

/// [`list_price`] on `day`: a price the model had then ([`PRICE_HISTORY`]) for a run of that day.
pub fn list_price_on(provider: &str, model: &str, day: chrono::NaiveDate) -> Option<(f64, f64)> {
    let name = priced_name(provider, model);
    let earlier = PRICE_HISTORY.iter().find(|(p, m, _, _, until)| {
        *p == provider
            && name.as_deref() == Some(*m)
            && chrono::NaiveDate::parse_from_str(until, "%Y-%m-%d").is_ok_and(|until| day < until)
    });
    match earlier {
        Some((_, _, input, output, _)) => Some((*input, *output)),
        None => list_price(provider, model),
    }
}

/// Whether the app knows the price of `provider/model` (the run view and the spending card
/// say when a cost limit cannot count a model).
pub fn has_list_price(provider: &str, model: &str) -> bool {
    if provider == ROUTER_PROVIDER {
        return router_prices().iter().any(|(known_model, _, _)| known_model == model);
    }
    list_price(provider, model).is_some()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_listed_price_is_accepted_and_counts_in_micro_dollars() {
        let mut registry = ModelRegistry::new();
        add_list_prices(&mut registry);
        for (provider, model, _, _) in LIST_PRICES {
            assert!(registry.price(provider, model).is_some(), "{provider}/{model}");
        }
        let price = registry.price("openai", "gpt-5.4-mini").expect("listed");
        // 1 000 input and 1 000 output tokens: 0.00075 + 0.0045 dollars = 5 250 micro-dollars.
        let usage = graphrt_core::Usage {
            prompt_tokens: 1_000,
            completion_tokens: 1_000,
            total_tokens: 2_000,
            ..Default::default()
        };
        assert_eq!(price.cost_micros(&usage), 5_250);
        assert_eq!(list_price("openai", "gpt-6-luna"), Some((0.10, 0.50)));
        assert_eq!(list_price("gemini", "gemini-2.5-pro"), list_price("gemini", "gemini-3.8-flash"), "billed as it");
        assert_eq!(list_price("gemini", "gemini-2.5-flash"), list_price("gemini", "gemini-3.5-flash-lite"));
        // Closed models keep their last price, for past runs; a dated name costs what its model costs.
        for closed in ["gpt-5", "gpt-5-mini", "gpt-5-nano", "o3", "o4-mini", "gpt-4.1-nano"] {
            assert!(has_list_price("openai", closed), "{closed}");
        }
        assert_eq!(list_price("openai", "gpt-4o-mini-2024-07-18"), list_price("openai", "gpt-4o-mini"));
        assert_eq!(list_price("anthropic", "claude-opus-4-5-20251101"), Some((5.0, 25.0)));
        assert_eq!(list_price("openai", "gpt-5.4-mini-2026-03-17"), list_price("openai", "gpt-5.4-mini"));
        // A run from before 1 December 2026 on gemini-2.5-pro cost the old rate.
        let day = |text: &str| chrono::NaiveDate::parse_from_str(text, "%Y-%m-%d").unwrap();
        assert_eq!(list_price_on("gemini", "gemini-2.5-pro", day("2026-11-20")), Some((1.25, 10.0)));
        assert_eq!(list_price_on("gemini", "gemini-2.5-pro", day("2026-12-01")), Some((1.50, 7.50)));
        assert!(has_list_price("anthropic", "claude-haiku-5-5"));
        assert!(has_list_price("bedrock", crate::bedrock::DEFAULT_MODELS[0]));
        assert!(has_list_price("bedrock", crate::bedrock::DEFAULT_MODELS[1]));
        assert!(is_paid_provider("bedrock"));
        assert!(is_paid_provider(ROUTER_PROVIDER), "Graphrt Credit is paid from the team's wallet");
        assert!(is_paid_provider("deepseek"), "DeepSeek bills per token; the app has no price for it");
        assert!(is_paid_provider("azure-openai"), "the company's own deployment bills per token");
        assert!(!is_paid_provider("ollama"));
        assert!(!is_paid_provider("codex-cli"));
        assert!(!is_paid_provider("claude-code-cli"));
        assert!(!has_list_price("ollama", "llama3.2"));
    }

    #[test]
    fn graphrt_credit_models_are_priced_by_the_router_once_its_prices_are_known() {
        let model = "test-only-flash-lite";
        assert!(!has_list_price(ROUTER_PROVIDER, model), "no price before the router gave one");
        remember_router_prices(&[(model.to_owned(), 0.30, 2.50)]);
        assert!(has_list_price(ROUTER_PROVIDER, model));
        assert_eq!(list_price(ROUTER_PROVIDER, model), Some((0.30, 2.50)));
        remember_router_prices(&[(model.to_owned(), 0.40, 3.00)]);
        assert_eq!(router_prices().iter().filter(|(known, _, _)| known == model).count(), 1);
        let mut registry = ModelRegistry::new();
        add_list_prices(&mut registry);
        assert!(registry.price(ROUTER_PROVIDER, model).is_some());
    }

    /// One rule for the three: a name `has_list_price` says yes for has its price, under that exact name, in the
    /// registry of a run and in the price file of an online copy. A name it says no for has neither.
    #[test]
    fn every_name_with_a_price_is_priced_in_a_run_and_online() {
        let names = [
            ("anthropic", "claude-haiku-4-5-20251001"),
            ("anthropic", "claude-opus-4-5-20251101"),
            ("openai", "gpt-4o-mini-2024-07-18"),
            ("openai", "gpt-5.4-mini-2026-03-17"),
            ("openai", "gpt-5.4\u{2011}mini"),
            ("openai", "ft:gpt-4o-mini-2024-07-18:acme::abc"),
            ("openai", "gpt-9"),
        ];
        let steps: String = names
            .iter()
            .enumerate()
            .map(|(index, (provider, name))| {
                format!(
                    "    - {{ id: s{index}, type: llm, model: {{ provider: {provider}, name: \"{name}\" }}, prompt_template: [ {{ role: user, text: hi }} ] }}\n"
                )
            })
            .collect();
        let flow = format!("version: \"1\"\nname: prices\ngraph:\n  nodes:\n{steps}  edges: []\n");
        let day = crate::model_lifecycle::today();
        let mut registry = ModelRegistry::new();
        add_prices_of_flows(&mut registry, &[flow.as_str()], day);
        let file: serde_json::Value =
            serde_json::from_str(&crate::deploy::agent_file::prices_file(&[flow.as_str()]).unwrap().unwrap()).unwrap();
        for (provider, name) in names {
            let priced = has_list_price(provider, name);
            assert_eq!(registry.price(provider, name).is_some(), priced, "{provider}/{name} in a run");
            assert_eq!(file["prices"][provider][name].is_object(), priced, "{provider}/{name} online");
        }
        assert!(has_list_price("anthropic", "claude-haiku-4-5-20251001"));
        assert!(!has_list_price("openai", "ft:gpt-4o-mini-2024-07-18:acme::abc"), "billed at its own rate");
        assert!(!has_list_price("openai", "gpt-5.4\u{2011}mini"), "not a name OpenAI knows, and no panic");
    }
}
