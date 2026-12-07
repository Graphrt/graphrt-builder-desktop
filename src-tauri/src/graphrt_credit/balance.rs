//! The wallet's balance for the Connections card and the low-credit banner, and the check that the
//! router accepts the token.
//!
//! `GET <router>/wallet` (the base URL ends in `/v1`) answers, for the caller of the token:
//! `{ "account_id", "personal": Wallet | null, "team": { "team_id", "role", "can_use", "can_top_up",
//! "wallet": Wallet } | null }` with `Wallet = { "available_micro", "paid_micro", "trial_micro",
//! "held_micro", "trial": { "status", "expires_at" } (personal only), "low_balance" (team only) }`.
//! A person's own token (collab access token) gets their personal wallet, plus the team's when the
//! request names a team they belong to; a service token gets what its headers name. A viewer sees the
//! team balance but `can_use` is false. 1 credit = Rp 1 = 1.000.000 micro. The wallet shown is the
//! team's when a team id is configured (Graphrt Studio), else the person's own.
//!
//! The router says nowhere to top up, so that page is configured (`GRAPHRT_TOP_UP_URL`).

use std::time::Duration;

use serde::{Deserialize, Serialize};

use super::{owner_headers, RouterConfig};
use crate::error::{AppError, AppResult};

const REQUEST_TIMEOUT: Duration = Duration::from_secs(10);
const MICRO_PER_CREDIT: i64 = 1_000_000;
/// A personal wallet has no "low" level of its own: under this many credits it counts as low.
const PERSONAL_LOW_CREDITS: i64 = 2_000;

/// What the screens show of the wallet.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CreditBalance {
    /// Whole credits available (1 credit = Rp 1); what a running step has held is not in it.
    pub credits: i64,
    /// The balance is low (the team's own level, or under [`PERSONAL_LOW_CREDITS`] for a person).
    pub low: bool,
    /// Where to top up (https), when configured and the person may.
    pub top_up_url: Option<String>,
    /// The wallet is the team's (Graphrt Studio) rather than the person's own.
    pub is_team_wallet: bool,
    /// The person may spend this wallet. False for a viewer of a team, who only sees the balance.
    pub can_use: bool,
    /// The free credit: `unclaimed`, `active`, `used_up` or `expired` (a personal wallet only).
    pub trial_status: Option<String>,
}

#[derive(Debug, Deserialize)]
struct Wallets {
    #[serde(default)]
    personal: Option<Wallet>,
    #[serde(default)]
    team: Option<TeamWallet>,
}

#[derive(Debug, Deserialize)]
struct TeamWallet {
    team_id: String,
    #[serde(default)]
    can_use: Option<bool>,
    #[serde(default)]
    can_top_up: Option<bool>,
    wallet: Wallet,
}

#[derive(Debug, Deserialize)]
struct Wallet {
    available_micro: i64,
    #[serde(default)]
    low_balance: Option<bool>,
    #[serde(default)]
    trial: Option<Trial>,
}

#[derive(Debug, Deserialize)]
struct Trial {
    status: String,
}

/// Picks the wallet to show and turns it into a [`CreditBalance`].
fn pick(wallets: Wallets, team_id: Option<&str>, top_up_url: Option<&str>) -> Option<CreditBalance> {
    let (wallet, is_team, can_use, can_top_up) = match team_id {
        Some(team) => {
            let team_wallet = wallets.team.filter(|wallet| wallet.team_id == team)?;
            // A service caller has no role to report: it is trusted to name the team.
            (team_wallet.wallet, true, team_wallet.can_use.unwrap_or(true), team_wallet.can_top_up.unwrap_or(true))
        }
        None => (wallets.personal?, false, true, true),
    };
    let credits = wallet.available_micro.div_euclid(MICRO_PER_CREDIT);
    Some(CreditBalance {
        credits,
        low: wallet.low_balance.unwrap_or(credits < PERSONAL_LOW_CREDITS) && can_use,
        top_up_url: top_up_url.filter(|url| url.starts_with("https://") && can_top_up).map(str::to_owned),
        is_team_wallet: is_team,
        can_use,
        trial_status: wallet.trial.map(|trial| trial.status),
    })
}

/// The balance of the wallet `token` may spend. Asking proves the router accepts the token.
///
/// # Errors
/// `Credentials` when the router rejects the token; `Model` when it cannot be reached, answers
/// something else, or has no wallet for this token (or team).
pub async fn fetch(config: &RouterConfig, token: &str) -> AppResult<CreditBalance> {
    let client = crate::conversations::channels::channel_http_client()?;
    let mut request = client.get(format!("{}/wallet", config.base_url)).bearer_auth(token).timeout(REQUEST_TIMEOUT);
    for (name, value) in owner_headers(token, config.team_id.as_deref(), config.user_id.as_deref(), None) {
        request = request.header(name, value);
    }
    let response = request
        .send()
        .await
        .map_err(|_| AppError::Model("could not reach Graphrt Credit; check the internet connection".into()))?;
    let status = response.status();
    if status == reqwest::StatusCode::UNAUTHORIZED || status == reqwest::StatusCode::FORBIDDEN {
        return Err(AppError::Credentials("Graphrt Credit did not accept this token".into()));
    }
    if status == reqwest::StatusCode::NOT_FOUND && config.team_id.is_some() {
        return Err(AppError::Model("Graphrt Credit does not know this team for this account".into()));
    }
    if !status.is_success() {
        return Err(AppError::Model(format!("Graphrt Credit answered {status}")));
    }
    let wallets: Wallets = response
        .json()
        .await
        .map_err(|_| AppError::Model("Graphrt Credit answered something this app does not understand".into()))?;
    pick(wallets, config.team_id.as_deref(), config.top_up_url.as_deref())
        .ok_or_else(|| AppError::Model("Graphrt Credit has no wallet for this account or team".into()))
}

#[cfg(test)]
pub(super) fn parse(
    body: &serde_json::Value,
    team_id: Option<&str>,
    top_up_url: Option<&str>,
) -> Option<CreditBalance> {
    serde_json::from_value::<Wallets>(body.clone()).ok().and_then(|wallets| pick(wallets, team_id, top_up_url))
}
