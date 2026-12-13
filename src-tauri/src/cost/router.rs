//! The router calls behind the estimate and the savings advice: `POST <router>/estimate`,
//! `/savings/plan` and `/savings/recommend`. They are read only: they hold no credit and call no
//! model. The person's Graphrt token goes along when there is one.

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
            let headers = crate::graphrt_credit::owner_headers(
                token,
                self.config.team_id.as_deref(),
                self.config.user_id.as_deref(),
                None,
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

#[cfg(test)]
mod tests {
    use super::*;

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
