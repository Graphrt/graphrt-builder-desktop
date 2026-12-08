//! Top up of the wallet Graphrt Credit charges: the app asks the router for a payment session and
//! opens the page it returns; it keeps no payment address of its own.
//!
//! The contract with the router (the billing service's `POST /v1/topups`, answered through the router
//! with the same collab access token; see `docs/graphrt-credit.md`):
//!
//! ```text
//! POST {base}/topups            Authorization: Bearer <account token>, Idempotency-Key: <uuid>
//! { "wallet": "personal" | "team", "team_id": "ws_..." (team only), "amount_idr": 50000 }
//! 201 { "topup_id", "status": "pending", "amount_idr", "fee_idr", "total_idr", "expires_at",
//!       "payment_url": "https://..." }          (or `actions: [{ descriptor: "WEB_URL", value }]`)
//! 400 invalid_request (amount under the minimum) | 401 | 403 or 404 team_not_found (not the owner)
//! 429 rate_limited | 502 / 503 (gateway unavailable) | 503 payments_not_configured
//! ```
//!
//! A router without the endpoint answers 404/405/501 (or `payments_not_configured`): that is not an
//! error to show raw, it is [`TopUpOutcome::Unavailable`], worded for the person by the screen. Only the
//! owner of a team may top up its wallet; the router decides, the screen only hides the button for
//! those the wallet says may not (`can_top_up`).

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
    Opened { topup_id: Option<String>, amount_idr: i64, fee_idr: Option<i64>, total_idr: Option<i64> },
    /// The router has no top up (yet), or its payments are not switched on.
    Unavailable,
    /// Only the owner of the team may top up its wallet.
    NotOwner,
    /// Under the minimum (or not a whole number of rupiah).
    AmountTooLow { minimum_idr: i64 },
    /// The sign in ended or the router does not know the account.
    SignInNeeded,
    /// The router or the payment service is busy: try again in a moment.
    Busy,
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

/// What a non-success answer means for the person.
fn refusal(status: u16, body: &Value) -> Option<TopUpOutcome> {
    let code = error_code(body);
    match (status, code) {
        (_, Some("payments_not_configured" | "not_configured")) => Some(TopUpOutcome::Unavailable),
        (_, Some("team_not_found" | "owner_required" | "forbidden")) | (403, _) => Some(TopUpOutcome::NotOwner),
        (401, _) => Some(TopUpOutcome::SignInNeeded),
        (400, Some("invalid_request" | "amount_too_low")) => {
            Some(TopUpOutcome::AmountTooLow { minimum_idr: MIN_TOP_UP_IDR })
        }
        (429 | 502 | 503, _) => Some(TopUpOutcome::Busy),
        // A router that has no such path: nothing recognizable in the body.
        (404 | 405 | 501, None) => Some(TopUpOutcome::Unavailable),
        _ => None,
    }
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
    let answer = response.bytes().await.unwrap_or_default();
    let parsed: Value = serde_json::from_slice(&answer).unwrap_or(Value::Null);
    if !(200..300).contains(&status) {
        return refusal(status, &parsed)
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
        }
    }
}
