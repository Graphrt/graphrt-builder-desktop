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
    /// How much the model is asked to reason (`low`, `medium`, `high`); empty asks nothing.
    #[serde(default)]
    reasoning_effort: String,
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
                reasoning_effort: String::new(),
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

/// `reasoning_effort` of `reply_limits.yaml`, as written there.
pub(super) fn reasoning_effort_setting() -> &'static str {
    &limits().reasoning_effort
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

/// The reply with `chunk`, what the model wrote after being asked for the rest, joined to `written`, what it wrote
/// before it stopped at the output limit.
///
/// Round 29 joined them with nothing between, and the document that came out did not parse four times in one turn: the
/// continuation opened a new fence inside the document (`  -` + "```yaml" + `    source: ...`), and the first part ended
/// on a space the stream had trimmed (`target:` + `country_list` became `target:country_list`). Each cost a repair
/// round that wrote the whole document again. The chunk is read as a document continues: its leading fence goes, and the
/// join is the first of a few that makes the document parse (as it is; with the space a trimmed end had; on a new line;
/// without a few words the chunk repeats from the end of the first part). When none parses, the plain join is kept and
/// the repair rounds see the document as before.
pub(super) fn join_continuation(written: &str, chunk: &str) -> String {
    let stripped = without_leading_fence(chunk);
    let mut variants: Vec<String> = vec![stripped.to_owned()];
    if let Some(rest) = without_repeated_end(written, stripped) {
        variants.push(rest);
    }
    let mut candidates: Vec<String> = Vec::new();
    for variant in &variants {
        candidates.push(format!("{written}{variant}"));
        // The end of the first part lost its space (`key:` / `-`), and the chunk starts at the value on the same line.
        let first_line_trimmed = match variant.split_once('\n') {
            Some((first, rest)) => format!("{}\n{rest}", first.trim_start()),
            None => variant.trim_start().to_owned(),
        };
        candidates.push(format!("{written} {first_line_trimmed}"));
        candidates.push(format!("{written}\n{variant}"));
    }
    candidates.iter().find(|candidate| parses(candidate)).cloned().unwrap_or_else(|| format!("{written}{stripped}"))
}

/// `chunk` without the fence that opens it (` ```yaml ` and the line break after it).
fn without_leading_fence(chunk: &str) -> &str {
    let trimmed = chunk.trim_start_matches([' ', '\t', '\r', '\n']);
    let Some(after) = trimmed.strip_prefix("```") else { return chunk };
    // The language word and the rest of that line.
    match after.split_once('\n') {
        Some((line, rest)) if line.trim().chars().all(|c| c.is_ascii_alphanumeric()) => rest,
        _ => chunk,
    }
}

/// `chunk` without its start when it repeats the end of `written` (some words, at least 12 characters).
fn without_repeated_end(written: &str, chunk: &str) -> Option<String> {
    let tail_start = written.len().saturating_sub(300);
    let tail_start = (tail_start..written.len()).find(|at| written.is_char_boundary(*at))?;
    let tail = &written[tail_start..];
    (12..=tail.len().min(chunk.len())).rev().find_map(|length| {
        let start = tail.len() - length;
        if !tail.is_char_boundary(start) || !chunk.is_char_boundary(length) {
            return None;
        }
        (tail[start..] == chunk[..length]).then(|| chunk[length..].to_owned())
    })
}

/// Whether the workflow document of `reply` is YAML that parses to a mapping with a `graph`.
fn parses(reply: &str) -> bool {
    let document = super::extract::workflow_yaml(reply);
    serde_saphyr::from_str::<serde_json::Value>(&document).is_ok_and(|value| value.get("graph").is_some())
}

#[cfg(test)]
mod tests;
