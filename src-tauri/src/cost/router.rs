//! The router calls behind the estimate and the savings advice: `POST <router>/estimate`,
//! `/savings/plan` and `/savings/recommend`. They are read only: they hold no credit and call no
//! model. The person's Graphrt token goes along when there is one. What the bodies hold is built
//! in [`super::outgoing`] only.

use std::time::Duration;

use futures::future::BoxFuture;
use serde_json::Value;

use crate::credentials::{CredentialStore, ModelProvider};
use crate::error::{AppError, AppResult};
use crate::graphrt_credit::RouterConfig;
use crate::storage::Database;

const TIMEOUT: Duration = Duration::from_secs(60);

/// Where prices come from. The app asks the router; tests give answers.
pub trait PriceSource: Send + Sync {
    /// `POST <router>/<path>` with a JSON body, the JSON answer.
    ///
    /// # Errors
    /// `Model` when the router cannot be reached, refuses (its words are kept) or answers
    /// something that is not JSON.
    fn post<'a>(&'a self, path: &'a str, body: &'a Value) -> BoxFuture<'a, AppResult<Value>>;
}

/// What a person reads when there is no Graphrt sign in to ask the router with.
const SIGN_IN_FOR_PRICES: &str =
    "Prices come from the Graphrt router, which needs a Graphrt sign in. Sign in from Connections > AI models (Graphrt Credit); the other models you use do not need it.";

/// What a person reads when the router does not accept the sign in that was sent.
const SIGN_IN_REFUSED: &str =
    "The Graphrt router did not accept the Graphrt sign in. Sign in again from Connections > AI models (Graphrt Credit).";

/// The error for an answer of the router that is not a success: a refused sign in is a credentials
/// problem with a way out, anything else keeps the router's words.
fn refusal(status: reqwest::StatusCode, message: &str) -> AppError {
    if status == reqwest::StatusCode::UNAUTHORIZED {
        return AppError::Credentials(SIGN_IN_REFUSED.into());
    }
    AppError::Model(format!("the Graphrt router said no ({status}): {message}"))
}

/// The Graphrt router, with the token of Graphrt Credit when the person has connected it.
pub struct RouterPrices {
    config: RouterConfig,
    token: Option<String>,
    client: reqwest::Client,
}

impl RouterPrices {
    /// The router named in settings (or the public one) and the stored Graphrt token.
    ///
    /// # Errors
    /// `InvalidInput` for a router address that cannot be used; `Credentials` when the sign in
    /// that the token stands for has ended.
    pub async fn connect(db: &Database, credentials: &CredentialStore) -> AppResult<Self> {
        let config = RouterConfig::load(db)?;
        let token = match credentials.read_api_key(ModelProvider::Graphrt)? {
            Some(stored) => Some(crate::graphrt_credit::account::resolve_token(&stored).await?),
            None => None,
        };
        let client = crate::conversations::channels::channel_http_client()?;
        Ok(Self { config, token, client })
    }
}

impl PriceSource for RouterPrices {
    fn post<'a>(&'a self, path: &'a str, body: &'a Value) -> BoxFuture<'a, AppResult<Value>> {
        Box::pin(async move {
            // The router answers these calls to a signed in caller only: without a token it would say
            // "invalid_token" (401), so ask for the sign in here, before the network.
            let Some(token) = &self.token else {
                return Err(AppError::Credentials(SIGN_IN_FOR_PRICES.into()));
            };
            let mut request = self
                .client
                .post(format!("{}/{path}", self.config.base_url))
                .header("content-type", "application/json")
                .timeout(TIMEOUT)
                .body(body.to_string())
                .bearer_auth(token);
            // A team-bound service token (Graphrt Studio) names the team and the member, as for a model call.
            let actor = crate::graphrt_credit::current_actor();
            let headers = crate::graphrt_credit::owner_headers(
                token,
                self.config.team_id.as_deref(),
                self.config.user_id.as_deref(),
                Some(&actor),
            );
            for (name, value) in headers {
                request = request.header(name, value);
            }
            let response = request.send().await.map_err(|_| {
                AppError::Model("could not reach the Graphrt router; check the internet connection".into())
            })?;
            let status = response.status();
            let text = response
                .text()
                .await
                .map_err(|_| AppError::Model("the answer of the Graphrt router was cut off".into()))?;
            let value: Value = serde_json::from_str(&text).map_err(|_| {
                AppError::Model(format!(
                    "the Graphrt router answered {status} with something this app does not understand"
                ))
            })?;
            if status.is_success() {
                return Ok(value);
            }
            let message = value.pointer("/error/message").and_then(Value::as_str).unwrap_or("no reason given");
            Err(refusal(status, message))
        })
    }
}

/// One million tokens: the router's estimate of a million input tokens (and none out), or of a million output
/// tokens at most, is the price per million of its price book.
const MILLION: u64 = 1_000_000;

/// The router's prices of Graphrt Credit `models`, as `(model, USD per million input tokens, per million output
/// tokens)`: the money of its price book, the same the wallet is charged. One `estimate` per model, which holds no
/// credit and calls no model. The `high` end is the one priced at the given tokens: input tokens given as such are
/// exact, and output tokens are the most a call may write.
///
/// # Errors
/// What [`PriceSource::post`] says (no sign in, no router); `Model` for a model the router has no price for or an
/// answer without the money.
pub async fn model_prices(source: &dyn PriceSource, models: &[String]) -> AppResult<Vec<(String, f64, f64)>> {
    let mut prices = Vec::with_capacity(models.len());
    for model in models {
        let body = serde_json::json!({ "calls": [
            { "model": model, "input_tokens": MILLION, "max_output_tokens": 0 },
            { "model": model, "input_tokens": 0, "max_output_tokens": MILLION },
        ]});
        let answer = source.post("estimate", &body).await?;
        let per_million = |index: usize| {
            answer
                .pointer(&format!("/calls/{index}/cost/high/usd_micro"))
                .and_then(Value::as_u64)
                // Micro dollars of a million tokens are dollars per million.
                .map(|micro| micro as f64 / 1_000_000.0)
                .ok_or_else(|| AppError::Model(format!("the Graphrt router gave no price for {model}")))
        };
        prices.push((model.clone(), per_million(0)?, per_million(1)?));
    }
    Ok(prices)
}

/// The Graphrt Credit models (`graphrt/<model>`) the workflows `flows` use and `engine::prices` has no price for yet:
/// the model names without the `graphrt/` prefix.
///
/// # Errors
/// `Workflow` when a document cannot be read.
pub fn unpriced_router_models(flows: &[String]) -> AppResult<Vec<String>> {
    let mut models: Vec<String> = Vec::new();
    for flow in flows {
        for model in crate::agent_graph::abilities::models_without_price_in(flow)? {
            if let Some(name) = model.strip_prefix(&format!("{}/", crate::engine::prices::ROUTER_PROVIDER)) {
                if !models.iter().any(|known| known == name) {
                    models.push(name.to_owned());
                }
            }
        }
    }
    Ok(models)
}

/// Asks `source` for the price of every Graphrt Credit model of `flows` that has none yet and keeps the answers
/// (`engine::prices`), so a spending limit per run counts them. Nothing is asked when every model is priced.
///
/// # Errors
/// `Workflow` when a document cannot be read; what [`model_prices`] says when the router cannot price a model
/// (nothing is kept then: the run or the check says the model is unpriced).
pub async fn remember_router_prices_of(source: &dyn PriceSource, flows: &[String]) -> AppResult<()> {
    let models = unpriced_router_models(flows)?;
    if models.is_empty() {
        return Ok(());
    }
    let prices = model_prices(source, &models).await?;
    crate::engine::prices::remember_router_prices(&prices);
    Ok(())
}

/// [`remember_router_prices_of`] with the router named in settings and the stored Graphrt sign in. Nothing is
/// connected when every model of `flows` is priced. A router that cannot price a model is only logged: the model
/// stays unpriced, and the run or the check says so.
///
/// # Errors
/// `Workflow` when a document cannot be read; as [`RouterPrices::connect`] (no sign in, no usable router address).
pub async fn remember_router_prices_for(
    db: &Database,
    credentials: &CredentialStore,
    flows: &[String],
) -> AppResult<()> {
    if unpriced_router_models(flows)?.is_empty() {
        return Ok(());
    }
    let router = RouterPrices::connect(db, credentials).await?;
    if let Err(error) = remember_router_prices_of(&router, flows).await {
        log::warn!("Graphrt Credit prices: {error}");
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A router whose price book has one model: 0.30 dollars per million input tokens, 2.50 per million output.
    struct PriceBook(std::sync::Mutex<Vec<Value>>);

    impl PriceSource for PriceBook {
        fn post<'a>(&'a self, path: &'a str, body: &'a Value) -> BoxFuture<'a, AppResult<Value>> {
            Box::pin(async move {
                assert_eq!(path, "estimate");
                self.0.lock().unwrap().push(body.clone());
                if body["calls"][0]["model"] != "gemini-3.5-flash-lite" {
                    return Err(AppError::Model("the Graphrt router said no (422): model_not_priced".into()));
                }
                let cost = |call: &Value| {
                    let micro = call["input_tokens"].as_u64().unwrap() * 3 / 10
                        + call["max_output_tokens"].as_u64().unwrap() * 25 / 10;
                    serde_json::json!({ "cost": { "low": { "usd_micro": 0 }, "expected": { "usd_micro": micro / 2 }, "high": { "usd_micro": micro } } })
                };
                let calls: Vec<Value> = body["calls"].as_array().unwrap().iter().map(cost).collect();
                Ok(serde_json::json!({ "calls": calls }))
            })
        }
    }

    #[tokio::test]
    async fn the_prices_per_million_come_from_the_routers_estimate_and_an_unpriced_model_is_an_error() {
        let book = PriceBook(std::sync::Mutex::new(Vec::new()));
        let prices = model_prices(&book, &["gemini-3.5-flash-lite".to_owned()]).await.unwrap();
        assert_eq!(prices, [("gemini-3.5-flash-lite".to_owned(), 0.30, 2.50)]);
        let asked = book.0.lock().unwrap().clone();
        assert_eq!(asked[0]["calls"][0]["input_tokens"], MILLION);
        assert_eq!(asked[0]["calls"][1]["max_output_tokens"], MILLION);
        let error = model_prices(&book, &["unknown-model".to_owned()]).await.unwrap_err();
        assert!(error.to_string().contains("model_not_priced"), "{error}");
    }

    const CREDIT_AGENT: &str = "version: \"1\"\nname: faq\ngraph:\n  nodes:\n    - { id: start, type: start }\n    - id: write\n      type: llm\n      model: { provider: graphrt, name: gemini-3.5-flash-lite }\n      prompt_template: [{ role: user, text: hi }]\n    - id: other\n      type: llm\n      model: { provider: openai, name: some-unlisted-model }\n      prompt_template: [{ role: user, text: hi }]\n    - { id: end, type: end }\n  edges:\n    - { source: start, target: write }\n    - { source: write, target: other }\n    - { source: other, target: end }\n";

    #[test]
    fn only_graphrt_credit_models_without_a_price_are_asked_for() {
        // Another name than the router test below: the kept prices are shared by the tests of a process.
        let agent = CREDIT_AGENT.replace("gemini-3.5-flash-lite", "listing-only-model");
        let flows = [agent.clone(), agent];
        assert_eq!(unpriced_router_models(&flows).unwrap(), ["listing-only-model"]);
    }

    /// The failure of a Test run on Graphrt Studio: the router's price was only known after a deploy asked for it,
    /// so a run with a cost budget stopped with `price_missing` before any model call.
    #[tokio::test]
    async fn a_run_asks_the_router_for_the_price_of_a_graphrt_credit_model_it_does_not_know() {
        let flows = [CREDIT_AGENT.to_owned()];
        let book = PriceBook(std::sync::Mutex::new(Vec::new()));
        let mut registry = graphrt_llm::ModelRegistry::new();
        crate::engine::prices::add_list_prices(&mut registry);
        assert!(registry.price("graphrt", "gemini-3.5-flash-lite").is_none(), "unpriced before the router is asked");

        remember_router_prices_of(&book, &flows).await.unwrap();

        let mut registry = graphrt_llm::ModelRegistry::new();
        crate::engine::prices::add_list_prices(&mut registry);
        let price = registry.price("graphrt", "gemini-3.5-flash-lite").expect("priced from the router's answer");
        let usage = graphrt_core::Usage { prompt_tokens: 1_000_000, total_tokens: 1_000_000, ..Default::default() };
        assert_eq!(price.cost_micros(&usage), 300_000, "0.30 dollars per million input tokens");
        // One estimate per model and no model call: the router is not asked again for a priced model.
        let asked = book.0.lock().unwrap().len();
        remember_router_prices_of(&book, &flows).await.unwrap();
        assert_eq!(book.0.lock().unwrap().len(), asked);
    }

    #[tokio::test]
    async fn a_router_that_cannot_price_the_model_keeps_it_unpriced_and_says_why() {
        let flows = [CREDIT_AGENT.replace("gemini-3.5-flash-lite", "model-the-router-lacks")];
        let book = PriceBook(std::sync::Mutex::new(Vec::new()));
        let error = remember_router_prices_of(&book, &flows).await.unwrap_err();
        assert!(error.to_string().contains("model_not_priced"), "{error}");
        assert!(!crate::engine::prices::has_list_price("graphrt", "model-the-router-lacks"));
    }

    fn prices(token: Option<&str>) -> RouterPrices {
        RouterPrices {
            // Nothing listens here: a test that reaches the network fails with "could not reach".
            config: RouterConfig::new("http://127.0.0.1:9", None).unwrap(),
            token: token.map(str::to_owned),
            client: crate::conversations::channels::channel_http_client().unwrap(),
        }
    }

    #[tokio::test]
    async fn without_a_graphrt_sign_in_the_person_is_asked_to_sign_in_and_the_router_is_not_called() {
        let error = prices(None).post("estimate", &serde_json::json!({})).await.unwrap_err();
        assert!(
            matches!(&error, AppError::Credentials(words) if words.contains("Connections > AI models")),
            "{error:?}"
        );
    }

    #[tokio::test]
    async fn with_a_token_the_router_is_asked() {
        let error = prices(Some("gca1.test")).post("estimate", &serde_json::json!({})).await.unwrap_err();
        assert!(matches!(&error, AppError::Model(words) if words.contains("could not reach")), "{error:?}");
    }

    #[test]
    fn a_401_of_the_router_says_sign_in_again_and_other_refusals_keep_the_router_words() {
        let refused = refusal(reqwest::StatusCode::UNAUTHORIZED, "missing or invalid router token");
        assert!(matches!(&refused, AppError::Credentials(words) if words.contains("Sign in again")), "{refused:?}");
        let other = refusal(reqwest::StatusCode::UNPROCESSABLE_ENTITY, "model x has no price");
        assert!(matches!(&other, AppError::Model(words) if words.contains("422") && words.contains("no price")));
    }
}
