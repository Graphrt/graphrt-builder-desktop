//! Top up of the wallet Graphrt Credit charges: the app asks the router for a payment session and
//! opens the page it returns; it keeps no payment address of its own.
//!
//! The contract with the router (final, router #14 / billing #16; `docs/errors.md` and
//! `docs/router-api.openapi.yaml` of Graphrt/graphrt-router):
//!
//! ```text
//! POST {base}/topups            Authorization: Bearer <account token>, Idempotency-Key: <uuid>
//! { "wallet": "personal" | "team", "team_id": "ws_..." (team only), "amount_idr": 50000 }
//! 201 { "topup_id", "status": "pending", "amount_idr", "fee_idr": 0, "total_idr", "expires_at",
//!       "payment_url": "https://..." }
//! ```
//!
//! No `channel_code` is sent: the answer is one hosted page (Midtrans Snap) where the payer picks the payment method.
//! The page decides which methods exist, so the app names none and never shows a fee or a method of its own. The
//! payment gateway is the owner's choice and may change again; nothing the person sees names it.
//!
//! Errors are `{ "error": { "code", "message", "reason"? } }`, `message` starts with the code word, and the status
//! tells the meaning apart (`owner_required` is 403 here but 400 for a model call):
//!
//! | Status | Code word | The person reads |
//! | --- | --- | --- |
//! | 400 | `invalid_request` (`reason` `amount_too_small`, `amount_out_of_range`) | under the minimum / over the limit |
//! | 401 | `invalid_token` | sign in again |
//! | 403 | `owner_required` (404 `team_not_found`) | only a team owner can top up |
//! | 409 | `idempotency_conflict` (404 `topup_not_found`) | start again |
//! | 429 | `rate_limit_exceeded` + `Retry-After` | try again in N seconds |
//! | 502 | `payment_gateway_rejected` | the payment service refused, nothing charged |
//! | 503 | `payment_gateway_unavailable` + `Retry-After`, `billing_unavailable`, `identity_unavailable` | busy, try again |
//! | 503 | `payments_not_configured` | not available yet |
//!
//! A router without the endpoint answers 404/405/501 with no code word: that is [`TopUpOutcome::Unavailable`], not an
//! error to show raw. Only the owner of a team may top up its wallet; the router decides, the screen only hides the
//! button for those the wallet says may not (`can_top_up`). The credit arrives after the gateway confirms; the app
//! reads the wallet (`GET /v1/wallet`) until the balance goes up.

use std::time::Duration;

use serde::{Deserialize, Serialize};
use serde_json::{json, Value};

use super::{account, RouterConfig};
use crate::error::{AppError, AppResult};

/// The smallest top up, in rupiah (= credits). The router enforces it too.
pub const MIN_TOP_UP_IDR: i64 = 50_000;
/// A sanity ceiling for what is typed; the router has its own limits.
pub const MAX_TOP_UP_IDR: i64 = 1_000_000_000;
const REQUEST_TIMEOUT: Duration = Duration::from_secs(20);

/// What starting a top up led to: the payment page, or a reason the screen words for the person.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(tag = "status", rename_all = "snake_case", rename_all_fields = "camelCase")]
pub enum TopUpOutcome {
    /// The payment page was opened in the browser.
    /// `payment_url` is where it was opened: Graphrt Studio runs on a server, so its page opens it in the
    /// person's own browser.
    Opened {
        topup_id: Option<String>,
        amount_idr: i64,
        fee_idr: Option<i64>,
        total_idr: Option<i64>,
        payment_url: String,
    },
    /// The router has no top up (yet), or its payments are not switched on.
    Unavailable,
    /// Only the owner of the team may top up its wallet.
    NotOwner,
    /// Under the minimum (or not a whole number of rupiah).
    AmountTooLow { minimum_idr: i64 },
    /// More than the payment service takes in one top up.
    AmountOutOfRange,
    /// The sign in ended or the router does not know the account.
    SignInNeeded,
    /// The router wants a signed in account for a top up and was given another kind of token (a team server's
    /// service token, or an API key): not "sign in ended", the way in is to sign in with a Graphrt account.
    AccountNeeded,
    /// Too many tries, or the router or the payment service is busy: try again, in `retry_after_secs` when the router
    /// says (`Retry-After`).
    Busy { retry_after_secs: Option<u64> },
    /// The payment service refused to create the payment. Nothing was charged.
    GatewayRejected,
    /// This attempt clashed with an earlier one (same key, other request): start again.
    TryAgain,
}

/// A payment session the router created.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Session {
    pub topup_id: Option<String>,
    pub amount_idr: i64,
    pub fee_idr: Option<i64>,
    pub total_idr: Option<i64>,
    /// Where to pay (https, no credentials in it).
    pub payment_url: String,
}

/// The router's answer: a session to open, or the outcome to show.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Created {
    Session(Session),
    Refused(TopUpOutcome),
}

#[derive(Debug, Deserialize)]
struct SessionBody {
    #[serde(default)]
    topup_id: Option<String>,
    #[serde(default)]
    amount_idr: Option<i64>,
    #[serde(default)]
    fee_idr: Option<i64>,
    #[serde(default)]
    total_idr: Option<i64>,
    #[serde(default)]
    payment_url: Option<String>,
    #[serde(default)]
    actions: Vec<Action>,
}

#[derive(Debug, Deserialize)]
struct Action {
    descriptor: String,
    value: String,
}

/// A payment page the app may open: https, with a host, and no user name or password in it.
fn safe_payment_url(url: &str) -> Option<String> {
    let url = url.trim();
    let rest = url.strip_prefix("https://")?;
    let authority = rest.split(['/', '?', '#']).next().unwrap_or_default();
    let ok = !authority.is_empty() && !authority.contains('@') && !url.chars().any(|c| c.is_control() || c == ' ');
    ok.then(|| url.to_owned())
}

/// The error code word of a router answer (`{"error":{"code"}}`), when it has one.
fn error_code(body: &Value) -> Option<&str> {
    body.pointer("/error/code").and_then(Value::as_str)
}

/// What a non-success answer means for the person. The status decides first: `owner_required` is 403 for a top up
/// but 400 for a model call without owner headers (that one is not a reason to say "not the owner").
fn refusal(status: u16, retry_after_secs: Option<u64>, body: &Value, account_token: bool) -> Option<TopUpOutcome> {
    let code = error_code(body);
    let reason = body.pointer("/error/reason").and_then(Value::as_str);
    let busy = Some(TopUpOutcome::Busy { retry_after_secs });
    match (status, code) {
        (_, Some("payments_not_configured" | "not_configured")) => Some(TopUpOutcome::Unavailable),
        (403, Some("owner_required")) | (404, Some("team_not_found")) => Some(TopUpOutcome::NotOwner),
        (401, _) if account_token => Some(TopUpOutcome::SignInNeeded),
        (401, _) => Some(TopUpOutcome::AccountNeeded),
        (400, Some("invalid_request")) => match reason {
            None | Some("amount_too_small") => Some(TopUpOutcome::AmountTooLow { minimum_idr: MIN_TOP_UP_IDR }),
            Some("amount_out_of_range") => Some(TopUpOutcome::AmountOutOfRange),
            Some(_) => None,
        },
        (409, Some("idempotency_conflict")) | (404, Some("topup_not_found")) => Some(TopUpOutcome::TryAgain),
        (502, Some("payment_gateway_rejected")) => Some(TopUpOutcome::GatewayRejected),
        (429, _) | (503, Some("payment_gateway_unavailable" | "billing_unavailable" | "identity_unavailable")) => busy,
        (502, Some("billing_error")) => busy,
        // A router that has no such path: nothing recognizable in the body.
        (404 | 405 | 501, None) => Some(TopUpOutcome::Unavailable),
        _ => None,
    }
}

/// `Retry-After` as seconds (the router sends a number; a date is ignored).
fn retry_after(headers: &reqwest::header::HeaderMap) -> Option<u64> {
    headers.get(reqwest::header::RETRY_AFTER)?.to_str().ok()?.trim().parse().ok()
}

/// Asks the router for a payment session to top up the wallet of `config` (the team's when a team is set,
/// else the person's own) with `amount_idr`.
///
/// # Errors
/// `Credentials` when the sign in ended; `Model` when the router cannot be reached or answers
/// something this app does not understand.
pub async fn create(config: &RouterConfig, stored_token: &str, amount_idr: i64) -> AppResult<Created> {
    if !(MIN_TOP_UP_IDR..=MAX_TOP_UP_IDR).contains(&amount_idr) {
        return Ok(Created::Refused(TopUpOutcome::AmountTooLow { minimum_idr: MIN_TOP_UP_IDR }));
    }
    let token = account::resolve_token(stored_token).await?;
    create_with_token(config, &token, amount_idr).await
}

/// [`create`] with the bearer token given: the signed in account's access token (`gca1.`), which the router
/// requires for a top up. Graphrt Studio passes the access token of the owner who asks, for this one request; it is
/// never stored here or written to a log.
///
/// # Errors
/// `Model` when the router cannot be reached or answers something this app does not understand.
pub async fn create_with_token(config: &RouterConfig, token: &str, amount_idr: i64) -> AppResult<Created> {
    if !(MIN_TOP_UP_IDR..=MAX_TOP_UP_IDR).contains(&amount_idr) {
        return Ok(Created::Refused(TopUpOutcome::AmountTooLow { minimum_idr: MIN_TOP_UP_IDR }));
    }
    let account_token = super::is_account_token(token);
    let body = match &config.team_id {
        Some(team) => json!({ "wallet": "team", "team_id": team, "amount_idr": amount_idr }),
        None => json!({ "wallet": "personal", "amount_idr": amount_idr }),
    };
    let client = crate::conversations::channels::channel_http_client()?;
    let response = client
        .post(format!("{}/topups", config.base_url))
        .bearer_auth(token)
        .header("Idempotency-Key", uuid::Uuid::new_v4().to_string())
        .json(&body)
        .timeout(REQUEST_TIMEOUT)
        .send()
        .await
        .map_err(|_| AppError::Model("could not reach Graphrt Credit; check the internet connection".into()))?;
    let status = response.status().as_u16();
    let wait = retry_after(response.headers());
    let answer = response.bytes().await.unwrap_or_default();
    let parsed: Value = serde_json::from_slice(&answer).unwrap_or(Value::Null);
    if !(200..300).contains(&status) {
        return refusal(status, wait, &parsed, account_token)
            .map(Created::Refused)
            .ok_or_else(|| AppError::Model(format!("Graphrt Credit answered {status} to the top up")));
    }
    let session: SessionBody = serde_json::from_value(parsed)
        .map_err(|_| AppError::Model("Graphrt Credit answered something this app does not understand".into()))?;
    let page = session
        .payment_url
        .or_else(|| session.actions.into_iter().find(|action| action.descriptor == "WEB_URL").map(|a| a.value));
    // A session with no page to pay on (only a QR or an account number): nothing this app can open.
    let Some(page) = page else { return Ok(Created::Refused(TopUpOutcome::Unavailable)) };
    let payment_url = safe_payment_url(&page)
        .ok_or_else(|| AppError::Model("Graphrt Credit sent a payment page this app will not open".into()))?;
    Ok(Created::Session(Session {
        topup_id: session.topup_id,
        amount_idr: session.amount_idr.unwrap_or(amount_idr),
        fee_idr: session.fee_idr,
        total_idr: session.total_idr,
        payment_url,
    }))
}

impl Session {
    pub fn into_opened(self) -> TopUpOutcome {
        TopUpOutcome::Opened {
            topup_id: self.topup_id,
            amount_idr: self.amount_idr,
            fee_idr: self.fee_idr,
            total_idr: self.total_idr,
            payment_url: self.payment_url,
        }
    }
}
