//! Approximate list prices of the models people pick most, so an agent's "spending limit
//! per run" can be given in money (graphrt counts cost in millionths of a dollar here).
//!
//! graphrt ships no price list (prices change too often), so the app keeps this short one.
//! A model that is not listed costs nothing to the budget: graphrt then reports
//! `price_missing` and only the token limit applies, which the run view says. Models on
//! this computer (Ollama, local CLIs) cost nothing.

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
/// (`claude-opus-4-5` for `claude-opus-4-5-20251101`), else the name without a date.
fn priced_name(provider: &str, model: &str) -> Option<String> {
    let listed = |name: &str| LIST_PRICES.iter().any(|(p, m, _, _)| *p == provider && *m == name);
    if listed(model) {
        return Some(model.to_owned());
    }
    if let Some(base) = crate::model_lifecycle::listed_base_name(provider, model) {
        if listed(base) {
            return Some(base.to_owned());
        }
    }
    let base = crate::model_lifecycle::base_model(model);
    listed(&base).then_some(base)
}

/// Providers that bill per token (the others run on this computer and cost nothing). Graphrt Credit
/// ([`ROUTER_PROVIDER`]) bills the team's wallet at the router's prices, which this process knows only
/// for models it asked the router about (a run asks before it starts): a step on one it never asked
/// about has an unknown cost, never a free one.
const PAID_PROVIDERS: [&str; 5] = ["openai", "anthropic", "gemini", "bedrock", ROUTER_PROVIDER];

/// Whether models of `provider` cost money (an API provider, not a model on this computer).
pub fn is_paid_provider(provider: &str) -> bool {
    PAID_PROVIDERS.contains(&provider)
}

/// Gives `registry` the list prices of the known models, as of today.
pub(crate) fn add_list_prices(registry: &mut ModelRegistry) {
    add_list_prices_on(registry, crate::model_lifecycle::today());
}

/// Gives `registry` the list prices of the known models on `day` (a past run's day), the dated names of the
/// closing list included.
pub(crate) fn add_list_prices_on(registry: &mut ModelRegistry, day: chrono::NaiveDate) {
    let dated = crate::model_lifecycle::listed_names().filter_map(|(provider, name)| {
        let (input, output) = list_price_on(provider, name, day)?;
        Some((provider.to_owned(), name.to_owned(), input, output))
    });
    let listed = LIST_PRICES
        .iter()
        .map(|(provider, model, input, output)| {
            let (input, output) = list_price_on(provider, model, day).unwrap_or((*input, *output));
            ((*provider).to_owned(), (*model).to_owned(), input, output)
        })
        .chain(dated);
    let router =
        router_prices().into_iter().map(|(model, input, output)| (ROUTER_PROVIDER.to_owned(), model, input, output));
    for (provider, model, input, output) in listed.chain(router) {
        match Price::new(input, output) {
            Ok(price) => {
                registry.set_price(provider.clone(), model.clone(), price);
            }
            Err(error) => log::warn!("ignoring the price of {provider}/{model}: {error}"),
        }
    }
}

/// The list prices of `provider`'s models: `(model, input per million, output per million)`.
pub fn list_prices_of(provider: &str) -> Vec<(String, f64, f64)> {
    if provider == ROUTER_PROVIDER {
        return router_prices();
    }
    LIST_PRICES
        .iter()
        .filter(|(known_provider, _, _, _)| *known_provider == provider)
        .map(|(_, model, input, output)| ((*model).to_owned(), *input, *output))
        .collect()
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
        let mut registry = ModelRegistry::new();
        add_list_prices(&mut registry);
        assert!(registry.price("anthropic", "claude-opus-4-5-20251101").is_some(), "a money limit counts dated names");
        // A run from before 1 December 2026 on gemini-2.5-pro cost the old rate.
        let day = |text: &str| chrono::NaiveDate::parse_from_str(text, "%Y-%m-%d").unwrap();
        assert_eq!(list_price_on("gemini", "gemini-2.5-pro", day("2026-11-20")), Some((1.25, 10.0)));
        assert_eq!(list_price_on("gemini", "gemini-2.5-pro", day("2026-12-01")), Some((1.50, 7.50)));
        assert!(has_list_price("anthropic", "claude-haiku-5-5"));
        assert!(has_list_price("bedrock", crate::bedrock::DEFAULT_MODELS[0]));
        assert!(has_list_price("bedrock", crate::bedrock::DEFAULT_MODELS[1]));
        assert!(is_paid_provider("bedrock"));
        assert!(is_paid_provider(ROUTER_PROVIDER), "Graphrt Credit is paid from the team's wallet");
        assert!(!is_paid_provider("ollama"));
        assert!(!has_list_price("ollama", "llama3.2"));
    }

    #[test]
    fn graphrt_credit_models_are_priced_by_the_router_once_its_prices_are_known() {
        let model = "test-only-flash-lite";
        assert!(!has_list_price(ROUTER_PROVIDER, model), "no price before the router gave one");
        remember_router_prices(&[(model.to_owned(), 0.30, 2.50)]);
        assert!(has_list_price(ROUTER_PROVIDER, model));
        assert!(list_prices_of(ROUTER_PROVIDER).contains(&(model.to_owned(), 0.30, 2.50)));
        remember_router_prices(&[(model.to_owned(), 0.40, 3.00)]);
        assert_eq!(list_prices_of(ROUTER_PROVIDER).iter().filter(|(known, _, _)| known == model).count(), 1);
        let mut registry = ModelRegistry::new();
        add_list_prices(&mut registry);
        assert!(registry.price(ROUTER_PROVIDER, model).is_some());
    }
}
