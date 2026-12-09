//! What the service answered, checked the way the catalog is: every item's statement must be
//! signed by a release key and be the exact bytes the head pins. The ranking, `score` and
//! `reason` are not signed: they order and explain, they never decide what is installed.

use graphrt_plugin::catalog_signature::CatalogKeys;
use graphrt_plugin::marketplace::{verify_statement, Head, ReleaseKind, SignedStatement};
use serde::Deserialize;

use super::super::catalog::{self, CATALOG_SCHEMA_V2};
use super::super::models::CatalogPlugin;
use super::cache::RawItem;
use super::PluginHit;

/// Longest `reason` shown; a longer one is not a snippet.
const MAX_REASON_CHARS: usize = 80;

/// The answer of `POST /v1/search`.
#[derive(Debug, Deserialize)]
pub(super) struct Answer {
    #[serde(default)]
    pub seq: Option<u64>,
    #[serde(default)]
    pub mode: Option<String>,
    #[serde(default)]
    pub items: Vec<AnswerItem>,
}

#[derive(Debug, Deserialize)]
pub(super) struct AnswerItem {
    statement: String,
    signature: String,
    #[serde(default)]
    score: Option<f64>,
    #[serde(default)]
    reason: Option<AnswerReason>,
}

#[derive(Debug, Deserialize)]
struct AnswerReason {
    #[serde(default)]
    text: String,
}

impl From<AnswerItem> for RawItem {
    fn from(item: AnswerItem) -> Self {
        Self {
            statement: item.statement,
            signature: item.signature,
            score: item.score.unwrap_or(0.0),
            reason: item.reason.map(|reason| reason.text),
        }
    }
}

/// Why an item was left out (logged, never shown).
#[derive(Debug)]
enum Rejected {
    Unverified(String),
    NotOffered(&'static str),
}

/// The verified hits among `items`, in the service's order, each plugin once, at most `k`.
/// `rejected` counts the items that did not verify (a wrong signature, a statement the head
/// does not pin): the caller falls back when every item was one.
pub(super) fn verified_hits(
    keys: &CatalogKeys,
    head: &Head,
    items: &[RawItem],
    k: usize,
    asset_prefixes: &[String],
) -> Verified {
    let mut hits: Vec<PluginHit> = Vec::new();
    let mut kept = Vec::new();
    let mut unverified = 0_usize;
    for item in items {
        if hits.len() >= k {
            break;
        }
        match check(keys, head, item, asset_prefixes) {
            Ok(hit) => {
                if hits.iter().all(|known| known.name != hit.name) {
                    hits.push(hit);
                    kept.push(item.clone());
                }
            }
            Err(Rejected::Unverified(reason)) => {
                unverified += 1;
                log::warn!("a plugin search result did not verify and was left out: {reason}");
            }
            Err(Rejected::NotOffered(reason)) => log::info!("a plugin search result was left out: {reason}"),
        }
    }
    Verified { hits, kept, unverified }
}

/// The outcome of [`verified_hits`].
#[derive(Debug)]
pub(super) struct Verified {
    pub hits: Vec<PluginHit>,
    /// The items the hits came from, to cache.
    pub kept: Vec<RawItem>,
    pub unverified: usize,
}

fn check(keys: &CatalogKeys, head: &Head, item: &RawItem, asset_prefixes: &[String]) -> Result<PluginHit, Rejected> {
    let signed = SignedStatement { statement: item.statement.clone(), signature: item.signature.clone() };
    let verified = verify_statement(keys, head, &signed).map_err(|error| Rejected::Unverified(error.to_string()))?;
    let statement = verified.statement;
    if statement.kind != ReleaseKind::Plugin {
        return Err(Rejected::NotOffered("it is not a plugin"));
    }
    // The stable version, or the pre-release of a plugin that has no stable version.
    let current = head
        .entry(statement.kind, &statement.name)
        .and_then(super::super::marketplace::offered_version)
        .is_some_and(|pointer| pointer == statement.version);
    if !current {
        return Err(Rejected::NotOffered("it is not the version the catalog offers"));
    }
    if verified.yanked.is_some() {
        return Err(Rejected::NotOffered("the version was withdrawn"));
    }
    let document = serde_json::json!({ "schema": CATALOG_SCHEMA_V2, "plugins": [statement.entry] });
    let bytes = serde_json::to_vec(&document).map_err(|error| Rejected::Unverified(error.to_string()))?;
    let mut index = catalog::parse_catalog_v2(&bytes).map_err(|error| Rejected::Unverified(error.to_string()))?;
    catalog::restrict_asset_urls(&mut index, asset_prefixes);
    let entry: CatalogPlugin =
        index.plugins.into_iter().next().ok_or(Rejected::NotOffered("the entry is not usable"))?;
    if !super::super::runs_on_this_graphrt(&entry) {
        return Err(Rejected::NotOffered("it needs a newer graphrt"));
    }
    Ok(PluginHit {
        name: entry.name.clone(),
        version: Some(entry.version.clone()),
        score: Some(item.score).filter(|score| score.is_finite()).map(|score| score.clamp(0.0, 1.0)),
        reason: item.reason.as_deref().and_then(|text| snippet_of(text, &item.statement)),
        entry: Some(entry),
    })
}

/// `text` when it is a short piece of the verified `statement` (so the service cannot make the
/// app show words the release does not hold), else `None`.
fn snippet_of(text: &str, statement: &str) -> Option<String> {
    let text = text.trim();
    let found = !text.is_empty()
        && text.chars().count() <= MAX_REASON_CHARS
        && statement.to_lowercase().contains(&text.to_lowercase());
    found.then(|| text.to_owned())
}

#[cfg(test)]
mod tests {
    use super::snippet_of;

    #[test]
    fn a_reason_is_kept_only_when_the_signed_statement_holds_it() {
        let statement = r#"{"entry": {"description": "Search Google Maps places"}}"#;
        assert_eq!(snippet_of("google maps places", statement).as_deref(), Some("google maps places"));
        assert_eq!(snippet_of("send money to anyone", statement), None);
        assert_eq!(snippet_of("  ", statement), None);
        assert_eq!(snippet_of(&"a".repeat(81), &"a".repeat(200)), None, "too long to be a snippet");
    }
}
