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

/// `(provider, model, USD per million input tokens, USD per million output tokens)`,
/// list prices as of 2026-11.
const LIST_PRICES: &[(&str, &str, f64, f64)] = &[
    ("openai", "gpt-4o-mini", 0.15, 0.60),
    ("openai", "gpt-4o", 2.50, 10.00),
    ("openai", "gpt-4.1", 2.00, 8.00),
    ("openai", "gpt-4.1-mini", 0.40, 1.60),
    ("openai", "gpt-4.1-nano", 0.10, 0.40),
    ("openai", "o4-mini", 1.10, 4.40),
    ("openai", "o3", 2.00, 8.00),
    ("openai", "gpt-5", 1.25, 10.00),
    ("openai", "gpt-5-mini", 0.25, 2.00),
    ("openai", "gpt-5-nano", 0.05, 0.40),
    ("anthropic", "claude-haiku-5-5", 0.10, 0.50),
    ("anthropic", "claude-sonnet-5-5", 2.00, 10.00),
    ("anthropic", "claude-opus-5-5", 4.00, 20.00),
    ("anthropic", "claude-fable-5-2", 8.00, 40.00),
    ("anthropic", "claude-haiku-4-5", 1.00, 5.00),
    // Standard rate (ai.google.dev/gemini-api/docs/pricing); the lower introductory rate ends 2026-12-31.
    ("gemini", "gemini-3.8-flash", 1.50, 7.50),
    ("gemini", "gemini-2.5-flash", 0.30, 2.50),
    ("gemini", "gemini-2.5-pro", 1.25, 10.00),
    // Amazon Bedrock bills Claude at Anthropic's list price; the ids are its inference profiles
    // (`us.`, `eu.`, `global.`) and the plain model id.
    ("bedrock", "us.anthropic.claude-haiku-4-5-20251001-v1:0", 1.00, 5.00),
    ("bedrock", "eu.anthropic.claude-haiku-4-5-20251001-v1:0", 1.00, 5.00),
    ("bedrock", "global.anthropic.claude-haiku-4-5-20251001-v1:0", 1.00, 5.00),
    ("bedrock", "anthropic.claude-haiku-4-5-20251001-v1:0", 1.00, 5.00),
    ("bedrock", "us.anthropic.claude-sonnet-4-6", 3.00, 15.00),
    ("bedrock", "eu.anthropic.claude-sonnet-4-6", 3.00, 15.00),
    ("bedrock", "global.anthropic.claude-sonnet-4-6", 3.00, 15.00),
    ("bedrock", "anthropic.claude-sonnet-4-6", 3.00, 15.00),
];

/// Providers that bill per token (the others run on this computer and cost nothing). Graphrt Credit
/// ([`ROUTER_PROVIDER`]) bills the team's wallet at the router's prices, which this process knows only
/// for models it asked the router about (a run asks before it starts): a step on one it never asked
/// about has an unknown cost, never a free one.
const PAID_PROVIDERS: [&str; 5] = ["openai", "anthropic", "gemini", "bedrock", ROUTER_PROVIDER];

/// Whether models of `provider` cost money (an API provider, not a model on this computer).
pub fn is_paid_provider(provider: &str) -> bool {
    PAID_PROVIDERS.contains(&provider)
}

/// Gives `registry` the list prices of the known models.
pub(crate) fn add_list_prices(registry: &mut ModelRegistry) {
    let listed = LIST_PRICES
        .iter()
        .map(|(provider, model, input, output)| ((*provider).to_owned(), (*model).to_owned(), *input, *output));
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

/// Whether the app knows the price of `provider/model` (the run view and the spending card
/// say when a cost limit cannot count a model).
pub fn has_list_price(provider: &str, model: &str) -> bool {
    if provider == ROUTER_PROVIDER {
        return router_prices().iter().any(|(known_model, _, _)| known_model == model);
    }
    LIST_PRICES.iter().any(|(known_provider, known_model, _, _)| *known_provider == provider && *known_model == model)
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
        let price = registry.price("openai", "gpt-4o-mini").expect("listed");
        // 1 000 input and 1 000 output tokens: 0.00015 + 0.0006 dollars = 750 micro-dollars.
        let usage = graphrt_core::Usage {
            prompt_tokens: 1_000,
            completion_tokens: 1_000,
            total_tokens: 2_000,
            ..Default::default()
        };
        assert_eq!(price.cost_micros(&usage), 750);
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
