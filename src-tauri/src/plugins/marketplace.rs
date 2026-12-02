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
//!   exact bytes the head pins. Only each name's `stable` pointer is kept, never a yanked
//!   version, so the catalog view and auto-update never offer one. The statement's `entry` is
//!   the version's `index-v2.json` entry, so the result is parsed like `index-v2.json`.
//! - The head and statements are saved (`plugin-catalog-marketplace.json`) and verified again
//!   when read offline (expiry is not checked for the saved copy: it was fresh when fetched).
//!
//! | The marketplace | Then |
//! | --- | --- |
//! | cannot be reached, answers an error or something that is not JSON, or its head expired | the static `index-v2.json` is used, as before |
//! | answers with a document that does not verify, or an older `seq` | an error, the saved copy is used (no fallback) |

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime};

use graphrt_plugin::marketplace::{
    now_unix_seconds, parse_utc_seconds, verify_head, verify_statement, Channel, Head, MarketplaceError, ReleaseKind,
    SignedHead, SignedStatement, MAX_HEAD_BYTES,
};
use serde::{Deserialize, Serialize};

use super::catalog::{self, CATALOG_SCHEMA_V2};
use super::models::CatalogIndex;
use super::PluginService;
use crate::error::AppError;

/// The official marketplace.
pub const DEFAULT_MARKETPLACE_URL: &str = graphrt_plugin::marketplace::DEFAULT_MARKETPLACE_URL;
const SAVED_FILE_NAME: &str = "plugin-catalog-marketplace.json";
const STATE_FILE_NAME: &str = "plugin-marketplace-state.json";
const PAGE_SIZE: usize = 200;
const MAX_PAGES: usize = 100;
/// One page of up to 200 statements.
const MAX_PAGE_BYTES: u64 = 64 * 1024 * 1024;
const MAX_SAVED_BYTES: u64 = 256 * 1024 * 1024;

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

#[derive(Debug, Deserialize)]
struct ListPage {
    #[serde(default)]
    items: Vec<ListItem>,
    #[serde(default)]
    next_cursor: Option<String>,
}

#[derive(Debug, Deserialize)]
struct ListItem {
    statement: String,
    signature: String,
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

/// Builds the catalog from a verified head and the statements: the `stable` pointer of
/// every plugin and skill, never a yanked one, parsed like `index-v2.json`.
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
            .and_then(|entry| entry.pointer(Channel::Stable))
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
        let unavailable = MarketplaceFetchError::Unavailable;
        let keys = self.catalog_files.keys.shared().map_err(MarketplaceFetchError::Refused)?;
        let head_bytes = self
            .downloader
            .fetch(&format!("{base}/v1/head"), MAX_HEAD_BYTES as u64 + 8192, timeout, None)
            .await
            .map_err(unavailable)?;
        let signed: SignedHead = serde_json::from_slice(&head_bytes).map_err(|error| {
            MarketplaceFetchError::Unavailable(AppError::InvalidInput(format!(
                "{base}/v1/head is not a signed head: {error}"
            )))
        })?;
        let public_key = keys
            .verify(signed.head.as_bytes(), &signed.signature)
            .map(|verified| verified.public_key)
            .map_err(|error| MarketplaceFetchError::Refused(refused(base, &MarketplaceError::from(error))))?;
        let mut state = read_state(&source.state);
        let highest_seen = state.marketplaces.get(base).and_then(|keys| keys.get(&public_key)).copied();
        let head = match verify_head(&keys, &signed, now_unix_seconds(), highest_seen) {
            Ok(head) => head,
            Err(error @ MarketplaceError::Expired { .. }) => {
                return Err(MarketplaceFetchError::Unavailable(AppError::InvalidInput(error.to_string())))
            }
            Err(error) => return Err(MarketplaceFetchError::Refused(refused(base, &error))),
        };
        let mut statements = Vec::new();
        for section in ["plugins", "skills"] {
            let mut cursor: Option<String> = None;
            for _ in 0..MAX_PAGES {
                let mut url = format!("{base}/v1/{section}?limit={PAGE_SIZE}");
                if let Some(cursor) = &cursor {
                    url.push_str(&format!("&cursor={}", urlencoding_digits(cursor)));
                }
                let page_bytes =
                    self.downloader.fetch(&url, MAX_PAGE_BYTES, timeout, None).await.map_err(unavailable)?;
                let page: ListPage = serde_json::from_slice(&page_bytes).map_err(|error| {
                    MarketplaceFetchError::Unavailable(AppError::InvalidInput(format!("{url}: {error}")))
                })?;
                statements.extend(page.items.into_iter().map(|item| (item.statement, item.signature)));
                match page.next_cursor {
                    Some(next) if !next.is_empty() => cursor = Some(next),
                    _ => break,
                }
            }
        }
        let mut index = build_index(&keys, &head.head, &statements)
            .map_err(|error| MarketplaceFetchError::Refused(refused(base, &error)))?;
        catalog::restrict_asset_urls(&mut index, &self.catalog_files.asset_prefixes);
        state
            .marketplaces
            .entry(base.clone())
            .or_default()
            .insert(public_key, head.head.seq.max(highest_seen.unwrap_or(0)));
        match serde_json::to_vec_pretty(&state) {
            Ok(bytes) => catalog::write_cache(&source.state, &bytes),
            Err(error) => log::warn!("could not remember the marketplace head: {error}"),
        }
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
        Ok(index)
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
