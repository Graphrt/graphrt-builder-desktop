//! Checking the token, and the wallet's balance for the Connections card and the low-credit banner.
//!
//! The router's published API (`docs/router-api.openapi.yaml`) has no wallet call: it serves
//! `POST /v1/chat/completions` only, and tells the balance in the `x-graphrt-balance` header of an
//! answer. The billing service has `GET /v1/wallets/{id}/balance`, but for the router's service
//! token, not for a person's. So [`verify_token`] proves the token without a model call, and
//! [`fetch`] asks for a wallet list that today's router does not serve (a `404` is "no balance to
//! show", not an error); the card then says the balance is not available. When the router or an
//! accounts service offers it, `GET <router>/me/wallets` is expected to answer `{ "wallets": [ { "owner_kind": "user" | "team",
//! "owner_ref": "...", "balance_micro": 12500000000, "low_balance": false,
//! "top_up_url": "https://..." } ] }`. 1 credit = Rp 1 = 1.000.000 micro. The wallet shown is
//! the team's when a team id is configured (Graphrt Studio), else the person's own.

use std::time::Duration;

use serde::{Deserialize, Serialize};

use super::RouterConfig;
use crate::error::{AppError, AppResult};

const REQUEST_TIMEOUT: Duration = Duration::from_secs(10);
const MICRO_PER_CREDIT: i64 = 1_000_000;

/// What the screens show of the wallet.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CreditBalance {
    /// Whole credits available (1 credit = Rp 1); what a running step has held is not in it.
    pub credits: i64,
    /// The router says the balance is low (below the person's or team's warning level).
    pub low: bool,
    /// Where to top up (https only), when the router says.
    pub top_up_url: Option<String>,
    /// The wallet is the team's (Graphrt Studio) rather than the person's own.
    pub is_team_wallet: bool,
}

#[derive(Debug, Deserialize)]
struct WalletList {
    #[serde(default)]
    wallets: Vec<Wallet>,
}

#[derive(Debug, Deserialize)]
struct Wallet {
    owner_kind: String,
    #[serde(default)]
    owner_ref: Option<String>,
    balance_micro: i64,
    #[serde(default)]
    low_balance: bool,
    #[serde(default)]
    top_up_url: Option<String>,
}

/// Picks the wallet to show and turns it into a [`CreditBalance`].
fn pick(list: WalletList, team_id: Option<&str>) -> Option<CreditBalance> {
    let wallet = list.wallets.into_iter().find(|wallet| match team_id {
        Some(team) => wallet.owner_kind == "team" && wallet.owner_ref.as_deref() == Some(team),
        None => wallet.owner_kind == "user",
    })?;
    Some(CreditBalance {
        credits: wallet.balance_micro.div_euclid(MICRO_PER_CREDIT),
        low: wallet.low_balance,
        top_up_url: wallet.top_up_url.filter(|url| url.starts_with("https://")),
        is_team_wallet: wallet.owner_kind == "team",
    })
}

/// Proves the router accepts `token`, without a model call (so without spending credit).
///
/// The router checks the token before it reads the body, so a chat request with an empty body is
/// answered `401` for a wrong token and `400 invalid_body` for a good one, and nothing is charged.
///
/// # Errors
/// `Credentials` when the router rejects the token; `Model` when it cannot be reached or answers
/// something unexpected.
pub async fn verify_token(config: &RouterConfig, token: &str) -> AppResult<()> {
    let client = crate::conversations::channels::channel_http_client()?;
    let response = client
        .post(format!("{}/chat/completions", config.base_url))
        .bearer_auth(token)
        .header(reqwest::header::CONTENT_TYPE, "application/json")
        .body("{}")
        .timeout(REQUEST_TIMEOUT)
        .send()
        .await
        .map_err(|_| AppError::Model("could not reach Graphrt Credit; check the internet connection".into()))?;
    match response.status() {
        reqwest::StatusCode::UNAUTHORIZED | reqwest::StatusCode::FORBIDDEN => {
            Err(AppError::Credentials("Graphrt Credit did not accept this token".into()))
        }
        reqwest::StatusCode::BAD_REQUEST | reqwest::StatusCode::UNPROCESSABLE_ENTITY => Ok(()),
        status => Err(AppError::Model(format!("Graphrt Credit answered {status}"))),
    }
}

/// The balance of the wallet `token` may spend, or `None` when the router has no wallet call.
///
/// # Errors
/// `Credentials` when the router rejects the token; `Model` when it cannot be reached, answers
/// something else, or has no wallet for this token (or team).
pub async fn fetch(config: &RouterConfig, token: &str) -> AppResult<Option<CreditBalance>> {
    let client = crate::conversations::channels::channel_http_client()?;
    let response = client
        .get(format!("{}/me/wallets", config.base_url))
        .bearer_auth(token)
        .timeout(REQUEST_TIMEOUT)
        .send()
        .await
        .map_err(|_| AppError::Model("could not reach Graphrt Credit; check the internet connection".into()))?;
    let status = response.status();
    if status == reqwest::StatusCode::UNAUTHORIZED || status == reqwest::StatusCode::FORBIDDEN {
        return Err(AppError::Credentials("Graphrt Credit did not accept this token".into()));
    }
    if matches!(status.as_u16(), 404 | 405 | 501) {
        return Ok(None);
    }
    if !status.is_success() {
        return Err(AppError::Model(format!("Graphrt Credit answered {status}")));
    }
    let list: WalletList = response
        .json()
        .await
        .map_err(|_| AppError::Model("Graphrt Credit answered something this app does not understand".into()))?;
    pick(list, config.team_id.as_deref())
        .map(Some)
        .ok_or_else(|| AppError::Model("Graphrt Credit has no wallet for this account or team".into()))
}

#[cfg(test)]
pub(super) fn parse(body: &serde_json::Value, team_id: Option<&str>) -> Option<CreditBalance> {
    serde_json::from_value::<WalletList>(body.clone()).ok().and_then(|list| pick(list, team_id))
}
