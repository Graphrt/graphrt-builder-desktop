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
            let mut request = self
                .client
                .post(format!("{}/{path}", self.config.base_url))
                .header("content-type", "application/json")
                .timeout(TIMEOUT)
                .body(body.to_string());
            if let Some(token) = &self.token {
                request = request.bearer_auth(token);
                let headers = crate::graphrt_credit::owner_headers(
                    token,
                    self.config.team_id.as_deref(),
                    self.config.user_id.as_deref(),
                    None,
                );
                for (name, value) in headers {
                    request = request.header(name, value);
                }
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
            Err(AppError::Model(format!("the Graphrt router said no ({status}): {message}")))
        })
    }
}
