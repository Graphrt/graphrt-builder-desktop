//! The ways the router can say "not now" with HTTP 402, and what the person is told.
//!
//! The router starts every error message with its code word and `": "`
//! (`insufficient_credit: not enough credit for this request`, see the router's `docs/errors.md`),
//! because graphrt-llm turns a 402 into `LlmError::PaymentRequired` (a `BadRequest` or `Quota` in older
//! versions) that keeps only `error.message`.
//! The refusal is read from that word, not from the sentence after it, so the sentence can change.
//!
//! - `insufficient_credit`, `trial_hold_limit_exceeded`: the wallet (or the free credit's per
//!   request limit) cannot pay for the step: top up, or use your own key.
//! - `member_cap_exceeded`: the team owner's monthly limit for this member is reached: topping up
//!   does not help, the owner decides.
//! - `confirm_required`: the step is expensive compared with the balance, and the router wants a
//!   yes first. The person confirms and the next request carries `x-graphrt-confirm`.

use graphrt_llm::LlmError;
use serde::Serialize;

/// Longest router message kept for the "details" line.
const MAX_DETAIL_CHARS: usize = 500;

/// Why the router refused.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum RefusalKind {
    /// The balance does not cover the step: top up, or use your own key.
    InsufficientCredit,
    /// The step is expensive for this balance: ask first.
    ConfirmRequired,
    /// The team owner's monthly limit for this member is reached.
    MemberCapExceeded,
}

impl RefusalKind {
    /// The code word sent to the frontend as `details.reason`.
    pub fn code(self) -> &'static str {
        match self {
            Self::InsufficientCredit => "insufficient_credit",
            Self::ConfirmRequired => "confirm_required",
            Self::MemberCapExceeded => "member_cap_exceeded",
        }
    }

    /// The kind a router code word means, if it is a credit refusal.
    fn from_code_word(word: &str) -> Option<Self> {
        match word {
            "insufficient_credit" | "trial_hold_limit_exceeded" => Some(Self::InsufficientCredit),
            "confirm_required" => Some(Self::ConfirmRequired),
            "member_cap_exceeded" => Some(Self::MemberCapExceeded),
            _ => None,
        }
    }
}

/// A refusal with the router's own words (the estimate and the balance, when it gave them).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CreditRefusal {
    pub kind: RefusalKind,
    pub detail: String,
    /// The router's one time `confirm_token` of a `confirm_required`, when the message carried it
    /// (`confirm_token=<token>` at its end); sent back in `x-graphrt-confirm` once the person agrees.
    pub confirm_token: Option<String>,
}

impl CreditRefusal {
    /// The refusal inside a failed model call, if that is what it is.
    pub fn from_llm_error(error: &LlmError) -> Option<Self> {
        match error {
            // graphrt gave a bad request for a 402 at first, then a quota error, and now has a
            // variant of its own (`PaymentRequired`, never retried and never a failover).
            LlmError::BadRequest(message) | LlmError::Quota(message) | LlmError::PaymentRequired(message) => {
                Self::from_message(message)
            }
            _ => None,
        }
    }

    /// The refusal a router message says, if it starts with one of the credit code words.
    pub fn from_message(message: &str) -> Option<Self> {
        let message = message.trim();
        let word = message.split(':').next().unwrap_or_default().trim();
        let kind = RefusalKind::from_code_word(word)?;
        let detail: String = message.chars().take(MAX_DETAIL_CHARS).collect();
        let confirm_token = (kind == RefusalKind::ConfirmRequired).then(|| confirm_token_in(message)).flatten();
        Some(Self { kind, detail, confirm_token })
    }
}

/// The `confirm_token=<token>` the router puts at the end of a `confirm_required` message
/// (`confirm_required: <sentence> confirm_token=<token>`): the last such word, up to the next space.
fn confirm_token_in(message: &str) -> Option<String> {
    let (_, rest) = message.rsplit_once("confirm_token=")?;
    let token = rest.split_whitespace().next()?;
    (token.len() <= 512 && token.bytes().all(|byte| byte.is_ascii_graphic())).then(|| token.to_owned())
}
