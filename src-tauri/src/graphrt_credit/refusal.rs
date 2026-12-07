//! The ways the router can say "not now" with HTTP 402, and what the person is told.
//!
//! `insufficient_credit` (and `trial_hold_limit_exceeded`, the per request limit of the free
//! credit): the wallet cannot pay for the step. `confirm_required`: the step is expensive compared
//! with the balance, and the router wants a yes first (the person confirms, the next request
//! carries `x-graphrt-confirm: true`).
//!
//! The router puts the code word in `error.code`, but graphrt-llm turns a 402 into a plain
//! `BadRequest` that keeps only `error.message`. So the refusal is read from the message: the code
//! word when it is there, else the router's own fixed sentences (`ROUTER_PHRASES`, copied from the
//! router source). A router that starts its messages with the code word keeps working.

use graphrt_llm::LlmError;
use serde::Serialize;

/// Longest router message kept for the "details" line.
const MAX_DETAIL_CHARS: usize = 500;

/// What the router says (or its code word) when it wants a yes first.
const CONFIRM_PHRASES: [&str; 2] = ["confirm_required", "send it again with x-graphrt-confirm"];
/// What the router says (or its code words) when the balance, or the free credit's per request
/// limit, does not cover the step.
const INSUFFICIENT_PHRASES: [&str; 3] =
    ["insufficient_credit", "not enough credit for this request", "per request limit of the free credit"];

/// Why the router refused.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum RefusalKind {
    /// The balance does not cover the step: top up, or use your own key.
    InsufficientCredit,
    /// The step is expensive for this balance: ask first.
    ConfirmRequired,
}

impl RefusalKind {
    /// The router's code word, also sent to the frontend as `details.reason`.
    pub fn code(self) -> &'static str {
        match self {
            Self::InsufficientCredit => "insufficient_credit",
            Self::ConfirmRequired => "confirm_required",
        }
    }
}

/// A refusal with the router's own words (the estimate and the balance, when it gave them).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CreditRefusal {
    pub kind: RefusalKind,
    pub detail: String,
}

impl CreditRefusal {
    /// The refusal inside a failed model call, if that is what it is.
    pub fn from_llm_error(error: &LlmError) -> Option<Self> {
        match error {
            LlmError::BadRequest(message) => Self::from_message(message),
            _ => None,
        }
    }

    /// The refusal a router message says, if it names one of the two codes.
    pub fn from_message(message: &str) -> Option<Self> {
        let lowered = message.to_ascii_lowercase();
        let says = |words: &[&str]| words.iter().any(|word| lowered.contains(word));
        let kind = if says(&CONFIRM_PHRASES) {
            RefusalKind::ConfirmRequired
        } else if says(&INSUFFICIENT_PHRASES) {
            RefusalKind::InsufficientCredit
        } else {
            return None;
        };
        let detail: String = message.trim().chars().take(MAX_DETAIL_CHARS).collect();
        Some(Self { kind, detail })
    }
}
