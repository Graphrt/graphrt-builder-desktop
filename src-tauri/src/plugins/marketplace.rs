//! The plugin marketplace (plugins.graphrt.com) as the first source of the catalog.
//!
//! The marketplace serves documents signed by the graphrt-plugins release key; the server is
//! not trusted. The checks are `graphrt_plugin::marketplace`, the same code the `graphrt`
//! CLI uses:
//!
//! - `GET /v1/head` must verify, must not be expired, and its `seq` may not be lower than the
//!   highest one this computer accepted from that marketplace and key
//!   (`plugin-marketplace-state.json`, rollback protection).
//! - `GET /v1/plugins` and `/v1/skills` (all pages): every statement must verify and be the
//!   exact bytes the head pins. Only the version each name offers is kept ([`offered_version`]),
//!   never a yanked one, so the catalog view and auto-update never offer one. The statement's
//!   `entry` is the version's `index-v2.json` entry, so the result is parsed like `index-v2.json`.
//! - A name with no `stable` pointer but a `beta` one is only published as a pre-release (an
//!   experimental plugin whose stable versions were withdrawn, or a plugin not yet released as
//!   stable). Its pre-release is what the catalog offers: `GET /v1/plugins?channel=beta` is read
//!   for those names. Without this such a plugin did not exist for the app at all: the catalog,
//!   the builder and the install card never saw `google-maps-scraper` or `whatsapp-web`.
//! - The head and statements are saved (`plugin-catalog-marketplace.json`) and verified again
//!   when read offline (expiry is not checked for the saved copy: it was fresh when fetched).
//!
//! | The marketplace | Then |
//! | --- | --- |
//! | cannot be reached, answers an error or something that is not JSON, or its head expired | the static `index-v2.json` is used, as before |
//! | answers with a document that does not verify, or an older `seq` | an error, the saved copy is used (no fallback) |

use std::collections::{BTreeMap, HashMap};
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime};

use graphrt_plugin::marketplace::{
    now_unix_seconds, parse_utc_seconds, select_version, verify_head, verify_statement, Channel, Head, HeadEntry,
    MarketplaceError, ReleaseKind, SignedHead, SignedStatement, VerifiedHead, MAX_HEAD_BYTES, MAX_STATEMENT_BYTES,
};
use serde::{Deserialize, Serialize};

use super::catalog::{self, CATALOG_SCHEMA_V2};
use super::models::{CatalogIndex, CatalogPlugin};
use super::PluginService;
use crate::error::{AppError, AppResult};

/// The official marketplace.
pub const DEFAULT_MARKETPLACE_URL: &str = graphrt_plugin::marketplace::DEFAULT_MARKETPLACE_URL;
const SAVED_FILE_NAME: &str = "plugin-catalog-marketplace.json";
const STATE_FILE_NAME: &str = "plugin-marketplace-state.json";
const PAGE_SIZE: usize = 200;
const MAX_PAGES: usize = 100;
/// One page of up to 200 statements.
const MAX_PAGE_BYTES: u64 = 64 * 1024 * 1024;
const MAX_SAVED_BYTES: u64 = 256 * 1024 * 1024;
const MAX_STATS_BYTES: u64 = 4 * 1024 * 1024;
const STATEMENT_TIMEOUT: Duration = Duration::from_secs(30);
const SEARCH_TIMEOUT: Duration = Duration::from_secs(10);

/// Where the marketplace is and where its copies are kept.
#[derive(Debug, Clone)]
pub(super) struct MarketplaceSource {
    pub base_url: String,
    pub saved: PathBuf,
    pub state: PathBuf,
}

impl MarketplaceSource {
    pub fn new(base_url: &str, app_data_dir: &Path) -> Self {
        Self {
            base_url: base_url.trim_end_matches('/').to_owned(),
            saved: app_data_dir.join(SAVED_FILE_NAME),
            state: app_data_dir.join(STATE_FILE_NAME),
        }
    }

    /// Where statements may point icons and detail files: `<base>/blobs/`.
    pub fn blob_prefix(&self) -> String {
        format!("{}/blobs/", self.base_url)
    }
}

/// Why the marketplace was not used.
#[derive(Debug)]
pub(super) enum MarketplaceFetchError {
    /// Unreachable, an error answer or an expired head: the static index may be used.
    Unavailable(AppError),
    /// A document that does not verify, or a rollback: no other source, the saved copy is used.
    Refused(AppError),
}

/// A head that verified, with what the caller needs to remember its `seq`.
#[derive(Debug)]
pub(super) struct FetchedHead {
    pub signed: SignedHead,
    pub verified: VerifiedHead,
    pub public_key: String,
    state: State,
    pub highest_seen: Option<u64>,
}

impl FetchedHead {
    /// Remembers this head's `seq` as the lowest any later head may have (rollback protection).
    pub fn remember(mut self, source: &MarketplaceSource) {
        let seq = self.verified.head.seq.max(self.highest_seen.unwrap_or(0));
        remember_seq(source, &mut self.state, self.public_key, seq);
    }
}

fn remember_seq(source: &MarketplaceSource, state: &mut State, public_key: String, seq: u64) {
    state.marketplaces.entry(source.base_url.clone()).or_default().insert(public_key, seq);
    match serde_json::to_vec_pretty(state) {
        Ok(bytes) => catalog::write_cache(&source.state, &bytes),
        Err(error) => log::warn!("could not remember the marketplace head: {error}"),
    }
}

#[derive(Debug, Deserialize)]
struct ListPage {
    #[serde(default)]
    items: Vec<ListItem>,
    #[serde(default)]
    next_cursor: Option<String>,
}

#[derive(Debug, Deserialize)]
pub(super) struct ListItem {
    pub statement: String,
    pub signature: String,
}

/// What is saved for offline use: the head and the statements the catalog was built from.
#[derive(Debug, Default, Deserialize, Serialize)]
struct SavedMarketplace {
    base_url: String,
    head: String,
    head_signature: String,
    statements: Vec<(String, String)>,
}

/// Highest accepted head `seq` per marketplace URL, then per base64 public key.
#[derive(Debug, Default, Deserialize, Serialize)]
struct State {
    #[serde(default)]
    marketplaces: BTreeMap<String, BTreeMap<String, u64>>,
}

fn refused(base_url: &str, error: &MarketplaceError) -> AppError {
    AppError::InvalidInput(format!("the plugin marketplace {base_url} is not trusted: {error}"))
}

/// The version of a name the catalog offers: its `stable` pointer, or its `beta` pointer when the
/// name has no stable version (it is only published as a pre-release). `None` when the head
/// points at nothing.
///
/// @example `{stable: "1.0.0", beta: "1.1.0-beta.1"}` offers `1.0.0`;
/// `{stable: null, beta: "0.3.3-experimental.1"}` offers `0.3.3-experimental.1`.
pub(super) fn offered_version(entry: &HeadEntry) -> Option<&str> {
    entry.stable.as_deref().or(entry.beta.as_deref())
}

/// Whether a name is only published as a pre-release (see [`offered_version`]).
pub(super) fn is_prerelease_only(entry: &HeadEntry) -> bool {
    entry.stable.is_none() && entry.beta.is_some()
}

/// Whether `statement` (the text of a signed statement, not yet verified) is for a name of
/// `head` that is only published as a pre-release: what is kept from the `beta` listing. The
/// statement is still verified before anything of it is used.
pub(super) fn names_a_prerelease_only(head: &Head, statement: &str) -> bool {
    #[derive(Deserialize)]
    struct Named {
        kind: ReleaseKind,
        name: String,
    }
    serde_json::from_str::<Named>(statement)
        .ok()
        .and_then(|named| head.entry(named.kind, &named.name).map(is_prerelease_only))
        .unwrap_or(false)
}

/// Builds the catalog from a verified head and the statements: the offered version
/// ([`offered_version`]) of every plugin and skill, never a yanked one, parsed like `index-v2.json`.
fn build_index(
    keys: &graphrt_plugin::catalog_signature::CatalogKeys,
    head: &Head,
    statements: &[(String, String)],
) -> Result<CatalogIndex, MarketplaceError> {
    let mut plugins = Vec::new();
    let mut skills = Vec::new();
    for (text, signature) in statements {
        let signed = SignedStatement { statement: text.clone(), signature: signature.clone() };
        let verified = verify_statement(keys, head, &signed)?;
        let statement = verified.statement;
        let current = head
            .entry(statement.kind, &statement.name)
            .and_then(offered_version)
            .is_some_and(|pointer| pointer == statement.version);
        if !current || verified.yanked.is_some() {
            continue;
        }
        match statement.kind {
            ReleaseKind::Plugin => plugins.push(statement.entry),
            ReleaseKind::Skill => skills.push(statement.entry),
        }
    }
    let document = serde_json::json!({
        "schema": CATALOG_SCHEMA_V2,
        "generated_at": head.generated_at,
        "plugins": plugins,
        "skills": skills,
    });
    let bytes = serde_json::to_vec(&document)
        .map_err(|error| MarketplaceError::Malformed { document: "statement", reason: error.to_string() })?;
    catalog::parse_catalog_v2(&bytes)
        .map_err(|error| MarketplaceError::Malformed { document: "statement", reason: error.to_string() })
}

impl PluginService {
    /// The catalog from the marketplace (see the module docs); saved for offline use.
    pub(super) async fn download_marketplace_index(
        &self,
        source: &MarketplaceSource,
        timeout: Duration,
    ) -> Result<CatalogIndex, MarketplaceFetchError> {
        let base = &source.base_url;
        let keys = self.catalog_files.keys.shared().map_err(MarketplaceFetchError::Refused)?;
        let fetched = self.fetch_verified_head(source, timeout).await?;
        let FetchedHead { signed, verified, public_key, mut state, highest_seen } = fetched;
        let head = &verified.head;
        let mut statements = Vec::new();
        for (section, kind) in [("plugins", ReleaseKind::Plugin), ("skills", ReleaseKind::Skill)] {
            statements.extend(self.fetch_statements(base, section, None, timeout).await?);
            // Names with no stable version are only in the `beta` listing; the rest of that listing
            // (pre-releases of names that have a stable version) is not offered and not kept.
            if head.section(kind).values().any(is_prerelease_only) {
                let beta = self.fetch_statements(base, section, Some(Channel::Beta), timeout).await?;
                statements.extend(beta.into_iter().filter(|(statement, _)| names_a_prerelease_only(head, statement)));
            }
        }
        let mut index = build_index(&keys, head, &statements)
            .map_err(|error| MarketplaceFetchError::Refused(refused(base, &error)))?;
        catalog::restrict_asset_urls(&mut index, &self.catalog_files.asset_prefixes);
        remember_seq(source, &mut state, public_key, head.seq.max(highest_seen.unwrap_or(0)));
        let saved = SavedMarketplace {
            base_url: base.clone(),
            head: signed.head,
            head_signature: signed.signature,
            statements,
        };
        match serde_json::to_vec(&saved) {
            Ok(bytes) => catalog::write_cache(&source.saved, &bytes),
            Err(error) => log::warn!("could not save the marketplace catalog: {error}"),
        }
        self.remember_head(verified);
        self.refresh_downloads(base, timeout).await;
        Ok(index)
    }

    /// Every page of `GET /v1/<section>` (of `channel` when given): the statements with their
    /// signatures, not yet verified.
    async fn fetch_statements(
        &self,
        base: &str,
        section: &str,
        channel: Option<Channel>,
        timeout: Duration,
    ) -> Result<Vec<(String, String)>, MarketplaceFetchError> {
        let mut statements = Vec::new();
        let mut cursor: Option<String> = None;
        for _ in 0..MAX_PAGES {
            let mut url = format!("{base}/v1/{section}?limit={PAGE_SIZE}");
            if let Some(channel) = channel {
                url.push_str(&format!("&channel={}", channel.as_str()));
            }
            if let Some(cursor) = &cursor {
                url.push_str(&format!("&cursor={}", urlencoding_digits(cursor)));
            }
            let page_bytes = self
                .downloader
                .fetch(&url, MAX_PAGE_BYTES, timeout, None)
                .await
                .map_err(MarketplaceFetchError::Unavailable)?;
            let page: ListPage = serde_json::from_slice(&page_bytes).map_err(|error| {
                MarketplaceFetchError::Unavailable(AppError::InvalidInput(format!("{url}: {error}")))
            })?;
            statements.extend(page.items.into_iter().map(|item| (item.statement, item.signature)));
            match page.next_cursor {
                Some(next) if !next.is_empty() => cursor = Some(next),
                _ => break,
            }
        }
        Ok(statements)
    }

    /// `GET /v1/head`, checked as the catalog does: signature, expiry and no rollback below the
    /// highest `seq` this computer accepted. Nothing is remembered: the caller does that
    /// ([`remember_seq`]) once it trusts what it read.
    pub(super) async fn fetch_verified_head(
        &self,
        source: &MarketplaceSource,
        timeout: Duration,
    ) -> Result<FetchedHead, MarketplaceFetchError> {
        let base = &source.base_url;
        let keys = self.catalog_files.keys.shared().map_err(MarketplaceFetchError::Refused)?;
        let head_bytes = self
            .downloader
            .fetch(&format!("{base}/v1/head"), MAX_HEAD_BYTES as u64 + 8192, timeout, None)
            .await
            .map_err(MarketplaceFetchError::Unavailable)?;
        let signed: SignedHead = serde_json::from_slice(&head_bytes).map_err(|error| {
            MarketplaceFetchError::Unavailable(AppError::InvalidInput(format!(
                "{base}/v1/head is not a signed head: {error}"
            )))
        })?;
        let public_key = keys
            .verify(signed.head.as_bytes(), &signed.signature)
            .map(|verified| verified.public_key)
            .map_err(|error| MarketplaceFetchError::Refused(refused(base, &MarketplaceError::from(error))))?;
        let state = read_state(&source.state);
        let highest_seen = state.marketplaces.get(base).and_then(|keys| keys.get(&public_key)).copied();
        let verified = match verify_head(&keys, &signed, now_unix_seconds(), highest_seen) {
            Ok(head) => head,
            Err(error @ MarketplaceError::Expired { .. }) => {
                return Err(MarketplaceFetchError::Unavailable(AppError::InvalidInput(error.to_string())))
            }
            Err(error) => return Err(MarketplaceFetchError::Refused(refused(base, &error))),
        };
        Ok(FetchedHead { signed, verified, public_key, state, highest_seen })
    }

    /// The saved marketplace catalog and when it was saved, verified again; `None` when there
    /// is none or it does not verify (logged).
    pub(super) fn read_saved_marketplace(&self) -> Option<(CatalogIndex, SystemTime)> {
        let source = self.marketplace.as_ref()?;
        let metadata = std::fs::metadata(&source.saved).ok()?;
        if metadata.len() > MAX_SAVED_BYTES {
            log::warn!("ignoring the saved marketplace catalog {}: it is too large", source.saved.display());
            return None;
        }
        let saved_at = metadata.modified().ok()?;
        let bytes = std::fs::read(&source.saved).ok()?;
        let result = (|| -> Result<CatalogIndex, String> {
            let saved: SavedMarketplace = serde_json::from_slice(&bytes).map_err(|error| error.to_string())?;
            if saved.base_url != source.base_url {
                return Err(format!("it is from {}", saved.base_url));
            }
            let keys = self.catalog_files.keys.shared().map_err(|error| error.to_string())?;
            let signed = SignedHead { head: saved.head, signature: saved.head_signature };
            // Fresh when it was fetched: check it as of its own generation time.
            let generated = serde_json::from_str::<Head>(&signed.head)
                .ok()
                .and_then(|head| parse_utc_seconds(&head.generated_at))
                .unwrap_or_else(now_unix_seconds);
            let head = verify_head(&keys, &signed, generated, None).map_err(|error| error.to_string())?;
            let mut index = build_index(&keys, &head.head, &saved.statements).map_err(|error| error.to_string())?;
            catalog::restrict_asset_urls(&mut index, &self.catalog_files.asset_prefixes);
            self.remember_head_if_newer(head);
            Ok(index)
        })();
        match result {
            Ok(index) => Some((index, saved_at)),
            Err(error) => {
                log::warn!("ignoring the saved marketplace catalog {}: {error}", source.saved.display());
                None
            }
        }
    }
}

/// One published version of a plugin, for its page (Versions).
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PluginVersionInfo {
    pub version: String,
    /// `stable` or `beta` (a pre-release).
    pub channel: String,
    /// Why the version was withdrawn; it cannot be installed.
    pub yanked: Option<String>,
    /// The version the catalog offers (the stable channel).
    pub latest: bool,
    /// The newest beta, when it is newer than the stable version.
    pub latest_beta: bool,
    /// The version installed on this computer.
    pub installed: bool,
}

/// How often a plugin was downloaded (GitHub's release asset counts, read daily by the
/// marketplace; nothing about who downloaded). Unsigned: shown, never used to decide anything.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DownloadCounts {
    #[serde(default, alias = "total")]
    pub total: u64,
    #[serde(default, alias = "last_30_days")]
    pub last30_days: u64,
}

#[derive(Debug, Deserialize)]
struct StatsOverview {
    #[serde(default)]
    plugins: HashMap<String, Option<DownloadCounts>>,
}

/// `deprecated` is a reason string (or an object with one).
fn deprecation_text(deprecated: Option<&serde_json::Value>) -> Option<String> {
    match deprecated? {
        serde_json::Value::Null => None,
        serde_json::Value::String(reason) => Some(reason.clone()),
        other => Some(other.get("reason").and_then(serde_json::Value::as_str).unwrap_or("deprecated").to_owned()),
    }
}

impl PluginService {
    /// Reads `/v1/stats` (best effort: without it the catalog shows no counts).
    async fn refresh_downloads(&self, base: &str, timeout: Duration) {
        let url = format!("{base}/v1/stats");
        let overview = match self.downloader.fetch(&url, MAX_STATS_BYTES, timeout, None).await {
            Ok(bytes) => serde_json::from_slice::<StatsOverview>(&bytes).ok(),
            Err(error) => {
                log::info!("no plugin download counts ({error})");
                None
            }
        };
        let Some(overview) = overview else { return };
        let counts =
            overview.plugins.into_iter().filter_map(|(name, counts)| counts.map(|counts| (name, counts))).collect();
        if let Ok(mut slot) = self.marketplace_downloads.lock() {
            *slot = counts;
        }
    }

    /// Keeps a head that verified and wakes the yank enforcement (see `malware_yank`).
    pub(super) fn remember_head(&self, head: VerifiedHead) {
        if let Ok(mut slot) = self.marketplace_head.lock() {
            *slot = Some(head);
        }
        self.head_changed.notify_one();
    }

    /// Keeps a saved head only when nothing newer was fetched this session.
    pub(super) fn remember_head_if_newer(&self, head: VerifiedHead) {
        if let Ok(mut slot) = self.marketplace_head.lock() {
            if slot.as_ref().is_none_or(|known| known.head.seq < head.head.seq) {
                *slot = Some(head);
            }
        }
    }

    pub(super) fn known_verified_head(&self) -> Option<VerifiedHead> {
        self.marketplace_head.lock().ok().and_then(|slot| slot.clone())
    }

    pub(super) fn known_head(&self) -> Option<Head> {
        self.known_verified_head().map(|verified| verified.head)
    }

    /// Fills `deprecated` and `installed_version_yanked` of the catalog view from the head.
    pub(super) fn annotate_catalog(&self, catalog: &mut super::models::PluginCatalog) {
        if let Ok(downloads) = self.marketplace_downloads.lock() {
            for entry in &mut catalog.plugins {
                entry.downloads = downloads.get(&entry.name).cloned();
            }
        }
        let Some(head) = self.known_head() else { return };
        for entry in &mut catalog.plugins {
            let Some(head_entry) = head.entry(ReleaseKind::Plugin, &entry.name) else { continue };
            entry.deprecated = deprecation_text(head_entry.deprecated.as_ref());
            entry.installed_version_yanked =
                entry.installed_version.as_ref().and_then(|installed| head_entry.yanked.get(installed).cloned());
            entry.other_versions = head_entry.statements.len() > 1;
        }
    }

    /// Every version the marketplace pins for `name`, newest first; empty when the marketplace
    /// is not in use (the static index knows one version).
    ///
    /// # Errors
    /// Only when the catalog cannot be read at all.
    pub async fn plugin_versions(&self, name: &str) -> AppResult<Vec<PluginVersionInfo>> {
        if self.marketplace.is_none() {
            return Ok(Vec::new());
        }
        if self.known_head().is_none() {
            self.fetch_catalog().await?;
        }
        let Some(head) = self.known_head() else { return Ok(Vec::new()) };
        let Some(entry) = head.entry(ReleaseKind::Plugin, name) else { return Ok(Vec::new()) };
        let installed = self.snapshot().plugin(name).map(|plugin| plugin.version.clone());
        let mut versions: Vec<PluginVersionInfo> = entry
            .statements
            .keys()
            .map(|version| PluginVersionInfo {
                version: version.clone(),
                channel: if version.contains('-') { "beta" } else { "stable" }.to_owned(),
                yanked: entry.yanked.get(version).cloned(),
                latest: entry.stable.as_deref() == Some(version.as_str()),
                latest_beta: entry.beta.as_deref() == Some(version.as_str()),
                installed: installed.as_deref() == Some(version.as_str()),
            })
            .collect();
        versions.sort_by(|left, right| compare_versions(&right.version, &left.version));
        Ok(versions)
    }

    /// The catalog entry of one version the head pins, from its verified statement. A yanked
    /// version is refused.
    ///
    /// # Errors
    /// `NotFound` without a marketplace or for a version it does not pin, `InvalidInput` for a
    /// yanked one or a statement that does not verify, the download error otherwise.
    pub(super) async fn marketplace_entry(&self, name: &str, version: &str) -> AppResult<CatalogPlugin> {
        let source = self
            .marketplace
            .as_ref()
            .ok_or_else(|| AppError::NotFound(format!("plugin {name} {version}: the marketplace is not in use")))?;
        if self.known_head().is_none() {
            self.fetch_catalog().await?;
        }
        let head = self
            .known_head()
            .ok_or_else(|| AppError::NotFound(format!("plugin {name} {version}: the marketplace is not available")))?;
        select_version(&head, ReleaseKind::Plugin, name, Some(version), Channel::Stable, false).map_err(|error| {
            match error {
                MarketplaceError::NotPinned { .. } | MarketplaceError::UnknownName { .. } => {
                    AppError::NotFound(format!("plugin {name} {version} in the marketplace"))
                }
                other => AppError::InvalidInput(other.to_string()),
            }
        })?;
        let url = format!("{}/v1/plugins/{name}/{version}", source.base_url);
        let bytes = self.downloader.fetch(&url, MAX_STATEMENT_BYTES as u64 + 8192, STATEMENT_TIMEOUT, None).await?;
        let item: ListItem = serde_json::from_slice(&bytes)
            .map_err(|error| AppError::InvalidInput(format!("{url} is not a signed statement: {error}")))?;
        let keys = self.catalog_files.keys.shared()?;
        let signed = SignedStatement { statement: item.statement, signature: item.signature };
        let verified = verify_statement(&keys, &head, &signed).map_err(|error| refused(&source.base_url, &error))?;
        let statement = verified.statement;
        if statement.kind != ReleaseKind::Plugin || statement.name != name || statement.version != version {
            return Err(AppError::InvalidInput(format!(
                "{url}: the signed statement is for {} {}",
                statement.name, statement.version
            )));
        }
        let document = serde_json::json!({ "schema": CATALOG_SCHEMA_V2, "plugins": [statement.entry] });
        let bytes = serde_json::to_vec(&document).map_err(|error| AppError::Internal(error.to_string()))?;
        let mut index = catalog::parse_catalog_v2(&bytes)?;
        catalog::restrict_asset_urls(&mut index, &self.catalog_files.asset_prefixes);
        index.plugins.into_iter().next().ok_or_else(|| {
            AppError::InvalidInput(format!("plugin {name} {version}: the marketplace entry is not usable"))
        })
    }

    /// Plugin names matching `query` in the marketplace's ranking (unverified order, only used to
    /// sort the verified catalog). Empty when the marketplace is not in use or unreachable.
    pub async fn search_catalog_names(&self, query: &str) -> Vec<String> {
        let Some(source) = &self.marketplace else { return Vec::new() };
        let query = query.trim();
        if query.is_empty() {
            return Vec::new();
        }
        let url = format!("{}/v1/plugins?limit={PAGE_SIZE}&q={}", source.base_url, urlencoding_digits(query));
        let page = match self.downloader.fetch(&url, MAX_PAGE_BYTES, SEARCH_TIMEOUT, None).await {
            Ok(bytes) => serde_json::from_slice::<SearchPage>(&bytes).ok(),
            Err(error) => {
                log::info!("plugin search on the marketplace failed ({error}); the app filters its own list");
                None
            }
        };
        page.map(|page| page.items.into_iter().map(|item| item.name).collect()).unwrap_or_default()
    }
}

#[derive(Debug, Deserialize)]
struct SearchPage {
    #[serde(default)]
    items: Vec<SearchItem>,
}

#[derive(Debug, Deserialize)]
struct SearchItem {
    name: String,
}

/// Newest first for semver strings; numeric parts compared as numbers, a pre-release before its release.
fn compare_versions(left: &str, right: &str) -> std::cmp::Ordering {
    let parse = |version: &str| -> (Vec<u64>, Option<String>) {
        let (core, pre) = match version.split_once('-') {
            Some((core, pre)) => (core, Some(pre.to_owned())),
            None => (version, None),
        };
        (core.split('.').map(|part| part.parse().unwrap_or(0)).collect(), pre)
    };
    let (left_core, left_pre) = parse(left);
    let (right_core, right_pre) = parse(right);
    left_core.cmp(&right_core).then_with(|| match (left_pre, right_pre) {
        (None, None) => std::cmp::Ordering::Equal,
        (None, Some(_)) => std::cmp::Ordering::Greater,
        (Some(_), None) => std::cmp::Ordering::Less,
        (Some(left), Some(right)) => left.cmp(&right),
    })
}

/// A cursor is what the API returned (digits); anything else is percent-encoded.
fn urlencoding_digits(text: &str) -> String {
    text.bytes()
        .map(|byte| match byte {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'.' | b'_' | b'~' => (byte as char).to_string(),
            other => format!("%{other:02X}"),
        })
        .collect()
}

fn read_state(path: &Path) -> State {
    match std::fs::read(path) {
        Ok(bytes) => serde_json::from_slice(&bytes).unwrap_or_else(|error| {
            log::warn!("ignoring the unreadable {}: {error}", path.display());
            State::default()
        }),
        Err(_) => State::default(),
    }
}
