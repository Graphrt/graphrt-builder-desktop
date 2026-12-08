//! How long a reply of the builder may be, and what to do when the model stops at the limit.
//!
//! The sixteenth round's builder replies stopped at `max_tokens` 8,192 three times in five calls (the model spent
//! part of it thinking) with an unclosed bracket, and each was treated as a broken document: the repair round
//! sent the whole conversation and the model wrote the whole document again, 9,000 rupiah a time. The limit now
//! follows the provider ([`limit`], the numbers are in `reply_limits.yaml`), and a reply that still stops at the
//! limit (finish reason `length`) is continued: the model is asked only for the rest ([`CONTINUE`], in
//! `continue_reply.md`), which is added to what it wrote.

use std::sync::OnceLock;

use serde::Deserialize;

use super::ModelChoice;

const LIMITS: &str = include_str!("reply_limits.yaml");
/// What the model is told when its reply stopped at the limit.
pub(super) const CONTINUE: &str = include_str!("continue_reply.md");
/// Most continuations of one reply (a document of 60,000 tokens is not a workflow).
pub(super) const MAX_CONTINUATIONS: usize = 2;

#[derive(Debug, Deserialize)]
struct Limits {
    default: u32,
    providers: std::collections::BTreeMap<String, u32>,
    #[serde(default)]
    after_a_cut: std::collections::BTreeMap<String, u32>,
}

fn limits() -> &'static Limits {
    static PARSED: OnceLock<Limits> = OnceLock::new();
    PARSED.get_or_init(|| {
        serde_saphyr::from_str::<Limits>(LIMITS).unwrap_or_else(|error| {
            log::error!("reply_limits.yaml is not valid: {error}");
            Limits { default: 8192, providers: Default::default(), after_a_cut: Default::default() }
        })
    })
}

/// The most tokens the builder asks of `choice`'s provider in one reply.
pub(super) fn limit(choice: &ModelChoice) -> u32 {
    let table = limits();
    table.providers.get(choice.provider.registry_name()).copied().unwrap_or(table.default)
}

/// The limit of the requests that follow a reply of the same call that stopped at [`limit`]: never lower.
pub(super) fn limit_after_a_cut(choice: &ModelChoice) -> u32 {
    let raised = limits().after_a_cut.get(choice.provider.registry_name()).copied();
    raised.unwrap_or(0).max(limit(choice))
}

#[cfg(test)]
mod tests;
