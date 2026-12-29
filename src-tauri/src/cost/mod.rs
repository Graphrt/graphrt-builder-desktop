//! What a run costs before it runs, and which model steps a cheaper model serves as well
//! (`graphrt estimate`, `graphrt savings`, see graphrt's docs/cost.md).
//!
//! The prices and the comparison come from the Graphrt router (`POST <router>/estimate`,
//! `/savings/plan`, `/savings/recommend`: read only, they hold no credit and call no model). This
//! side reads the agent and its recording, asks, and shows the answer in rupiah. What is sent is
//! built in [`outgoing`] only: model names and the size of each call for the estimate and the
//! plan, and for the comparison also the step names, the AI answers and the tool calls the AI asked
//! for. The one thing that spends money is the test of a cheaper model ([`savings::try_models`]):
//! the person sees its cost, what is sent and to whom first, and agrees. That test calls only the
//! model being tried, and sends or saves nothing else.

pub mod declared;
pub mod estimate;
pub mod outgoing;
pub mod router;
pub mod savings;

use serde::Serialize;
use serde_json::Value;

/// A cost as the router gives it: a range and the middle guess, in whole rupiah.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Rupiah {
    pub low: u64,
    pub expected: u64,
    pub high: u64,
}

impl Rupiah {
    /// Reads a router `{low, expected, high}` of `{idr, usd_micro}`; a missing part is 0.
    pub fn from_span(span: Option<&Value>) -> Self {
        let end =
            |name: &str| span.and_then(|s| s.get(name)).and_then(|m| m.get("idr")).and_then(Value::as_u64).unwrap_or(0);
        Self { low: end("low"), expected: end("expected"), high: end("high") }
    }
}

#[cfg(test)]
mod tests;
