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
    #[serde(default)]
    tiers: Tiers,
}

/// The tier the builder asks Graphrt Credit for, by kind of call (`reply_limits.yaml`, `tiers`); empty is the router's own pick.
#[derive(Debug, Default, Deserialize)]
struct Tiers {
    #[serde(default)]
    repair: String,
    #[serde(default)]
    first_draft_of_a_change: String,
}

fn limits() -> &'static Limits {
    static PARSED: OnceLock<Limits> = OnceLock::new();
    PARSED.get_or_init(|| {
        serde_saphyr::from_str::<Limits>(LIMITS).unwrap_or_else(|error| {
            log::error!("reply_limits.yaml is not valid: {error}");
            Limits {
                default: 8192,
                providers: Default::default(),
                after_a_cut: Default::default(),
                tiers: Tiers::default(),
            }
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

/// The limit of the first request of a call of `stage`: a repair round of the builder on Graphrt Credit is fitted to
/// the balance by the router ([`is_repair`]), so it starts at the raised limit (`after_a_cut`) without the hold of it
/// asking to confirm; every other call starts at [`limit`]. Rounds 20 and 21: a repair that has to write the whole
/// document again (the first draft came from a small model) thinks and writes 16,000 tokens, stops at the limit and
/// needs a second call for the rest, that again spent 19,000: Rp 15,4 thousand of the Rp 26,9 thousand of p1.
pub(super) fn first_limit(stage: super::BuildStage, choice: &ModelChoice) -> u32 {
    if is_repair(stage, choice) {
        limit_after_a_cut(choice)
    } else {
        limit(choice)
    }
}

/// The tier a call of `stage` is pinned to on Graphrt Credit (`x-graphrt-pin-tier`), from the `tiers` of
/// `reply_limits.yaml`: the repair rounds, and (when set) the first draft of a change to an agent that exists
/// (`first_draft_of_a_change`; a new agent's first draft is never pinned). `None` is the router's own pick.
pub(super) fn pinned_tier(stage: super::BuildStage, change: bool, choice: &ModelChoice) -> Option<&'static str> {
    if choice.provider != crate::credentials::ModelProvider::Graphrt {
        return None;
    }
    let tiers = &limits().tiers;
    let wanted = match stage {
        super::BuildStage::Repairing => &tiers.repair,
        super::BuildStage::Drafting if change => &tiers.first_draft_of_a_change,
        _ => return None,
    };
    Some(wanted.trim()).filter(|tier| !tier.is_empty())
}

/// Whether a call of `stage` is a repair round of the builder on Graphrt Credit (a first draft, a question and the
/// checks are not). Repairs are small and the model has already written the document once, so two things are asked
/// of the router for them only: the tier is pinned ([`pinned_tier`]) (`x-graphrt-pin-tier`; short messages full of
/// error text are scored unsure and raised a tier), and the output limit is fitted to the balance
/// (`x-graphrt-fit-output: balance`, so a small balance is not refused for the hold of the whole limit). The first
/// draft gets neither: its tier is the router's to pick, and a first draft cut by the balance would be half a
/// workflow.
pub(super) fn is_repair(stage: super::BuildStage, choice: &ModelChoice) -> bool {
    stage == super::BuildStage::Repairing && choice.provider == crate::credentials::ModelProvider::Graphrt
}

/// A reply of a fitted call that stopped at the limit ended short because the balance held less than `asked`, not
/// because the model had more to say within the limit it asked for: it wrote fewer tokens than it asked to be
/// allowed. The router says so in `x-graphrt-max-tokens-limited-by` (and `x_graphrt.max_tokens`), which the model
/// client does not pass on; the token count tells the same thing.
pub(super) fn cut_by_balance(asked: u32, completion_tokens: u64) -> bool {
    completion_tokens < u64::from(asked)
}

/// What the person is told when a repair stopped short for want of credit: nothing of it is kept as the result.
pub(super) fn cut_by_balance_detail(written_tokens: u64, asked: u32) -> String {
    format!(
        "insufficient_credit: the balance of Graphrt Credit was not enough to finish this fix (the reply stopped at \
         {written_tokens} tokens of the {asked} it needed room for), so it was not saved; top up and try again"
    )
}

#[cfg(test)]
mod tests;
