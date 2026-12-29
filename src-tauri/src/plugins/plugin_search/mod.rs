//! Plugin search through the marketplace service (`POST /v1/search`): which plugins fit what the
//! person asked for. Plan: docs/plans/marketplace-plugin-search.md (appendices A, E, F, G).
//!
//! The service ranks; the app decides what to trust. Every item carries the signed statement of
//! the plugin, checked against the signed head like the catalog is ([`verify`]), and an item
//! that does not verify is dropped. The answer never errors to the caller:
//!
//! | Situation | Result |
//! | --- | --- |
//! | the same question was answered in the last 24 hours (same head) | [`SearchSource::Cache`], no request |
//! | the service answers within 3 seconds with items that verify | [`SearchSource::Service`], cached |
//! | some plugin is only published as a pre-release (experimental) | the `beta` ranking is asked too and merged by score; only the pre-release-only plugins of it are kept |
//! | the service is down, slow, throttled, or answers nonsense | [`SearchSource::Local`] |
//! | two failures in a row | the service is skipped for 5 minutes ([`breaker`]), [`SearchSource::Local`] |
//! | every item fails to verify, or the answer is from an older head | [`SearchSource::Local`], logged |
//! | search is switched off, or there is no marketplace | [`SearchSource::Local`], nothing sent |
//!
//! Local is the old word matcher over the saved catalog (`job_match` over installed and catalog plugins, then the catalog plugins
//! `prompt_guide::named_catalog_names` picks): its hits
//! carry no score. What is sent is only [`query::condense`]'s output (at most 300 characters,
//! with the emails, URLs, long numbers and paths it recognizes taken out), the count, and the
//! platform and app version the catalog already filters on. Only text the person typed is asked
//! here: the builder matches what the app writes itself on this computer
//! (`plugin_prompt::PluginQuery`).
//!
//! The switch is Settings > Privacy and data (`AppSettings::plugin_search_enabled`); the privacy
//! text is docs/privacy.md.

mod breaker;
mod cache;
pub(super) mod query;
mod verify;

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Mutex;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use graphrt_plugin::marketplace::{Channel, ReleaseKind};
use serde::Serialize;

use super::models::CatalogPlugin;
use super::{active, job_match, prompt_guide, PluginService};
use crate::error::{AppError, AppResult};
use breaker::Breaker;
use cache::{RawItem, SearchCache};

const CACHE_FILE_NAME: &str = "plugin-search-cache.json";
/// The service gets this long, connecting included.
pub(super) const SEARCH_TIMEOUT: Duration = Duration::from_secs(3);
/// Fetching the head the answer needs when none is known yet.
const HEAD_TIMEOUT: Duration = Duration::from_secs(3);
/// 20 statements of at most 256 KB.
const MAX_ANSWER_BYTES: u64 = 8 * 1024 * 1024;
/// Most plugins asked for; the service takes 1 to 20.
const MAX_K: usize = 20;

/// Where the hits came from.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum SearchSource {
    /// The marketplace service, just now.
    Service,
    /// An earlier answer of the service, less than a day old, verified again.
    Cache,
    /// The word matcher over the saved catalog: the service was not used or could not help.
    Local,
}

/// One plugin that fits the request.
// `version`, `score` and `reason` are for showing why a plugin was suggested; the prompts use the
// order only (a score depends on the model and changes when it does).
#[allow(dead_code)]
#[derive(Debug, Clone)]
pub(crate) struct PluginHit {
    pub name: String,
    pub version: Option<String>,
    /// 0 to 1, from the service (unsigned, only for order and display); `None` for a local hit.
    pub score: Option<f64>,
    /// A short piece of the plugin's signed entry that matched; `None` for a local hit.
    pub reason: Option<String>,
    /// The verified catalog entry; for a local hit, the one the saved catalog has, if any.
    pub entry: Option<CatalogPlugin>,
}

/// The result of [`PluginService::search_plugins`]: best match first.
#[derive(Debug, Clone)]
pub(crate) struct SearchOutcome {
    pub hits: Vec<PluginHit>,
    pub source: SearchSource,
}

/// What a service keeps for the search: the cache, the breaker and the switch.
#[derive(Debug)]
pub(super) struct SearchState {
    enabled: AtomicBool,
    breaker: Mutex<Breaker>,
    cache: Mutex<SearchCache>,
}

impl SearchState {
    pub fn new(app_data_dir: &std::path::Path) -> Self {
        Self {
            enabled: AtomicBool::new(true),
            breaker: Mutex::new(Breaker::default()),
            cache: Mutex::new(SearchCache::new(&app_data_dir.join(CACHE_FILE_NAME))),
        }
    }
}

#[derive(Serialize)]
struct Request<'a> {
    q: &'a str,
    k: usize,
    kind: &'static str,
    channel: &'static str,
    platform: String,
    app_version: &'a str,
}

fn unix_seconds() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |elapsed| elapsed.as_secs())
}

/// Why the service gave nothing to use.
#[derive(Debug)]
enum Setback {
    /// A failure of the service (counts toward the breaker).
    Service(String),
    /// An answer that cannot be trusted (not the service being down).
    Untrusted(String),
}

impl PluginService {
    /// Switches the marketplace search on or off (the person's privacy choice). Off, the
    /// search never leaves the computer: [`PluginService::search_plugins`] answers locally.
    pub(crate) fn set_plugin_search_enabled(&self, enabled: bool) {
        self.plugin_search.enabled.store(enabled, Ordering::SeqCst);
    }

    /// The plugins that fit `request`, at most `k`, best first. Never fails: when the service
    /// cannot be used the local matcher answers (see the module docs).
    pub(crate) async fn search_plugins(&self, request: &str, k: usize) -> SearchOutcome {
        let k = k.clamp(1, MAX_K);
        let local = || SearchOutcome { hits: self.local_hits(request, k), source: SearchSource::Local };
        let Some(source) = self.marketplace.as_ref() else { return local() };
        if !self.plugin_search.enabled.load(Ordering::SeqCst) {
            return local();
        }
        let condensed = query::condense(request);
        if condensed.is_empty() {
            return local();
        }
        if !self.breaker_allows() {
            log::info!("the plugin search service is skipped for a few minutes after failing twice");
            return local();
        }
        match self.search_service(source, &condensed, k).await {
            Ok(outcome) => outcome,
            Err(Setback::Service(reason)) => {
                self.search_failed(&reason);
                local()
            }
            Err(Setback::Untrusted(reason)) => {
                log::warn!("the plugin search answer was not used: {reason}");
                local()
            }
        }
    }

    async fn search_service(
        &self,
        source: &super::marketplace::MarketplaceSource,
        condensed: &str,
        k: usize,
    ) -> Result<SearchOutcome, Setback> {
        let keys = self.catalog_files.keys.shared().map_err(|error| Setback::Untrusted(error.to_string()))?;
        let mut head = match self.known_head() {
            Some(head) => head,
            None => self.fetch_head_for_search(source).await?,
        };
        let key = cache::key(&query::normalize(condensed), k, head.seq);
        let cached = self.plugin_search.cache.lock().ok().and_then(|mut cache| cache.get(&key, unix_seconds()));
        if let Some(items) = cached {
            let verified = verify::verified_hits(&keys, &head, &items, k, &self.catalog_files.asset_prefixes);
            if verified.unverified == 0 {
                return Ok(SearchOutcome { hits: verified.hits, source: SearchSource::Cache });
            }
            log::warn!("a cached plugin search answer no longer verifies; asking the service again");
        }
        // Plugins that are only published as a pre-release (experimental ones) are in the `beta`
        // ranking alone: both are asked, and the best of the two lists are kept.
        let asks_beta = head.section(ReleaseKind::Plugin).values().any(super::marketplace::is_prerelease_only);
        let (answer, beta_answer) = if asks_beta {
            let (stable, beta) = tokio::join!(
                self.ask_service(source, condensed, k, Channel::Stable),
                self.ask_service(source, condensed, k, Channel::Beta)
            );
            (stable?, Some(beta))
        } else {
            (self.ask_service(source, condensed, k, Channel::Stable).await?, None)
        };
        // An answer from a newer head needs that head to verify; an older one is a rollback.
        match answer.seq {
            Some(seq) if seq < head.seq => {
                return Err(Setback::Untrusted(format!("the answer is from head {seq}, older than {}", head.seq)));
            }
            Some(seq) if seq > head.seq => head = self.fetch_head_for_search(source).await?,
            _ => {}
        }
        log::info!("plugin search answered in mode {:?} with {} items", answer.mode, answer.items.len());
        let total = answer.items.len();
        let mut raw: Vec<RawItem> = answer.items.into_iter().map(RawItem::from).collect();
        // Without the pre-release ranking the answer is still good, only not kept for a day, so
        // the next search asks for it again.
        let mut whole = true;
        match beta_answer {
            Some(Ok(beta)) => {
                let prerelease_only = beta
                    .items
                    .into_iter()
                    .map(RawItem::from)
                    .filter(|item| super::marketplace::names_a_prerelease_only(&head, &item.statement));
                raw = merge_by_score(raw, prerelease_only.collect());
            }
            Some(Err(Setback::Service(reason) | Setback::Untrusted(reason))) => {
                whole = false;
                log::info!("the pre-release plugin ranking was not used ({reason})");
            }
            None => {}
        }
        let verified = verify::verified_hits(&keys, &head, &raw, k, &self.catalog_files.asset_prefixes);
        if total > 0 && verified.hits.is_empty() && verified.unverified > 0 {
            return Err(Setback::Untrusted("no item of the answer verified".to_owned()));
        }
        let key = cache::key(&query::normalize(condensed), k, head.seq);
        if whole {
            if let Ok(mut cache) = self.plugin_search.cache.lock() {
                cache.put(key, unix_seconds(), verified.kept);
            }
        }
        Ok(SearchOutcome { hits: verified.hits, source: SearchSource::Service })
    }

    /// `POST /v1/search` for one channel; the transport and parse outcome of the stable ranking
    /// is what the breaker counts.
    async fn ask_service(
        &self,
        source: &super::marketplace::MarketplaceSource,
        condensed: &str,
        k: usize,
        channel: Channel,
    ) -> Result<verify::Answer, Setback> {
        let body = serde_json::to_vec(&Request {
            q: condensed,
            k,
            kind: "plugin",
            channel: channel.as_str(),
            platform: super::platforms::current_platform_key(),
            app_version: &self.app_version,
        })
        .map_err(|error| Setback::Untrusted(error.to_string()))?;
        let url = format!("{}/v1/search", source.base_url);
        let bytes: AppResult<Vec<u8>> = self.downloader.post_json(&url, body, MAX_ANSWER_BYTES, SEARCH_TIMEOUT).await;
        let bytes = bytes.map_err(|error: AppError| Setback::Service(error.to_string()))?;
        let answer = serde_json::from_slice::<verify::Answer>(&bytes)
            .map_err(|error| Setback::Service(format!("{url} did not answer with search results: {error}")))?;
        if channel == Channel::Stable {
            self.search_succeeded();
        }
        Ok(answer)
    }

    /// The verified head, when this session has none yet: only the head is read, not the catalog.
    async fn fetch_head_for_search(
        &self,
        source: &super::marketplace::MarketplaceSource,
    ) -> Result<graphrt_plugin::marketplace::Head, Setback> {
        let fetched = self.fetch_verified_head(source, HEAD_TIMEOUT).await.map_err(|error| match error {
            super::marketplace::MarketplaceFetchError::Unavailable(error) => Setback::Service(error.to_string()),
            super::marketplace::MarketplaceFetchError::Refused(error) => Setback::Untrusted(error.to_string()),
        })?;
        let verified = fetched.verified.clone();
        fetched.remember(source);
        self.remember_head_if_newer(verified.clone());
        Ok(verified.head)
    }

    fn breaker_allows(&self) -> bool {
        self.plugin_search.breaker.lock().map_or(true, |breaker| breaker.allows(Instant::now()))
    }

    fn search_succeeded(&self) {
        if let Ok(mut breaker) = self.plugin_search.breaker.lock() {
            breaker.succeeded();
        }
    }

    fn search_failed(&self, reason: &str) {
        log::info!("the plugin search service did not help ({reason}); the saved catalog is used");
        if let Ok(mut breaker) = self.plugin_search.breaker.lock() {
            breaker.failed(Instant::now());
        }
    }

    /// The word matchers over the installed plugins and the saved catalog.
    fn local_hits(&self, request: &str, k: usize) -> Vec<PluginHit> {
        let snapshot = self.snapshot();
        local_hits(request, &snapshot.plugins, active::current_catalog().as_deref(), k)
    }
}

/// Whether `text` writes `name` out in full, as a word of its own (`state-store`, not `state-stores-x`).
fn names_in_full(text: &str, name: &str) -> bool {
    let part_of_a_name = |character: char| character.is_ascii_alphanumeric() || character == '-';
    text.match_indices(name).any(|(at, found)| {
        let before = text[..at].chars().next_back();
        let after = text[at + found.len()..].chars().next();
        !before.is_some_and(part_of_a_name) && !after.is_some_and(part_of_a_name)
    })
}

/// `outcome` with the catalog plugins `job` names in full put first: a person who writes
/// `state-store` or `whatsapp-web` has chosen that plugin, whatever the ranking says. The search
/// only sees the first 300 characters of a request and ranks by meaning, so a plugin named at the
/// end of a long request, for a small part of the job, was never listed (seen 2026-12-10: the
/// outreach starter names `state-store` in its last sentences and no draft used it). Only names
/// of two words or more count (`google-maps-scraper`): a one-word name (`email`, `slack`) is
/// also an everyday word. The names are matched on this computer; nothing more is sent.
pub(crate) fn with_plugins_named_in_full(
    mut outcome: SearchOutcome,
    job: &str,
    catalog: Option<&super::models::CatalogIndex>,
) -> SearchOutcome {
    let Some(catalog) = catalog else { return outcome };
    let lowered = job.to_lowercase();
    let named: Vec<&CatalogPlugin> = catalog
        .plugins
        .iter()
        .filter(|entry| entry.name.contains('-') && !entry.nodes.is_empty())
        .filter(|entry| names_in_full(&lowered, &entry.name))
        .collect();
    if named.is_empty() {
        return outcome;
    }
    outcome.hits.retain(|hit| !named.iter().any(|entry| entry.name == hit.name));
    let chosen = named.into_iter().map(|entry| PluginHit {
        name: entry.name.clone(),
        version: Some(entry.version.clone()),
        score: None,
        reason: None,
        entry: Some(entry.clone()),
    });
    outcome.hits = chosen.chain(outcome.hits).collect();
    outcome
}

/// Two rankings of the same question as one, best score first; on equal scores the items of
/// `first` come first. Both lists come from the same model, so their scores compare.
fn merge_by_score(first: Vec<RawItem>, second: Vec<RawItem>) -> Vec<RawItem> {
    let mut merged: Vec<RawItem> = first.into_iter().chain(second).collect();
    // A stable sort: each list keeps its own order among equal scores.
    merged.sort_by(|left, right| right.score.partial_cmp(&left.score).unwrap_or(std::cmp::Ordering::Equal));
    merged
}

/// The plugins whose words fit `request`, best first, at most `k`: the offline stand-in for the
/// marketplace search (`job_match`, then the plugins `named_by_job` picks).
pub(crate) fn local_hits(
    request: &str,
    installed: &[super::host::PluginState],
    catalog: Option<&super::models::CatalogIndex>,
    k: usize,
) -> Vec<PluginHit> {
    let mut names = job_match::ranked_names(request, installed, catalog, k);
    if let Some(catalog) = catalog {
        for name in prompt_guide::named_catalog_names(catalog, request) {
            if !names.contains(&name) {
                names.push(name);
            }
        }
    }
    names.truncate(k);
    names
        .into_iter()
        .map(|name| {
            let entry = catalog.and_then(|catalog| catalog.plugins.iter().find(|plugin| plugin.name == name));
            PluginHit {
                version: entry.map(|entry| entry.version.clone()),
                entry: entry.cloned(),
                name,
                score: None,
                reason: None,
            }
        })
        .collect()
}
