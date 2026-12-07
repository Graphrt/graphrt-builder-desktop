//! The two ways the router can say "not now" with HTTP 402, and what the person is told.
//!
//! `insufficient_credit`: the wallet cannot pay for the step. `confirm_required`: the step is
//! expensive compared with the balance, and the router wants a yes first (the person confirms,
//! the next request carries `x-graphrt-confirm`). graphrt-llm turns a 402 into a plain
//! `BadRequest` with the router's message, so the code word is read from that message: the
//! router puts it first (`insufficient_credit: your balance is Rp 1.200 ...`).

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
        let kind = if lowered.contains("confirm_required") {
            RefusalKind::ConfirmRequired
        } else if lowered.contains("insufficient_credit") {
            RefusalKind::InsufficientCredit
        } else {
            return None;
        };
        let detail: String = message.trim().chars().take(MAX_DETAIL_CHARS).collect();
        Some(Self { kind, detail })
    }
}
