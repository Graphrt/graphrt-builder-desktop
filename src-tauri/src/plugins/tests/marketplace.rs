//! The catalog from the plugin marketplace: verified with the shared `graphrt-plugin` checks,
//! the static index as the fallback when it is unavailable, never when it does not verify.
//! Documents are signed with the throwaway test key (see `tests.rs`).

use sha2::{Digest, Sha256};

use super::*;

pub(super) const MARKET: &str = "https://market.example.test";

pub(super) fn sha_hex(bytes: &[u8]) -> String {
    Sha256::digest(bytes).iter().map(|byte| format!("{byte:02x}")).collect()
}

pub(super) fn sign_with_comment(bytes: &[u8], comment: &str) -> String {
    let pair = &*TEST_CATALOG_KEY_PAIR;
    minisign::sign(Some(&pair.pk), &pair.sk, bytes, Some(comment), None).unwrap().into_string()
}

/// The fixture plugin packed with its manifest at `version`.
fn tarball_at(version: &str) -> Vec<u8> {
    tarball_asking(version, None)
}

/// [`tarball_at`] whose manifest asks for `permissions` (the manifest's own form) when given.
fn tarball_asking(version: &str, permissions: Option<&serde_json::Value>) -> Vec<u8> {
    let files: Vec<(String, Vec<u8>)> = fixture_files()
        .into_iter()
        .map(|(path, bytes)| {
            if path.ends_with("graphrt-plugin.json") {
                let mut manifest: serde_json::Value = serde_json::from_slice(&bytes).unwrap();
                manifest["version"] = version.into();
                if let Some(permissions) = permissions {
                    manifest["permissions"] = permissions.clone();
                }
                (path, serde_json::to_vec(&manifest).unwrap())
            } else {
                (path, bytes)
            }
        })
        .collect();
    tarball(&files, &[])
}

fn tarball_url_at(version: &str) -> String {
    format!("https://plugins.example.test/{PLUGIN}-{version}.tar.gz")
}

/// The fixture plugin's catalog entry at `version`, with the real tarball checksum.
fn entry(version: &str) -> serde_json::Value {
    entry_for(version, &tarball_at(version))
}

/// The catalog entry of `tarball` at `version`. Its permissions are the fixture's own, whatever
/// the tarball's manifest asks for.
fn entry_for(version: &str, tarball: &[u8]) -> serde_json::Value {
    let index: serde_json::Value = serde_json::from_slice(&catalog_json(
        version,
        &tarball_url_at(version),
        &super::super::archive::sha256_hex(tarball),
        tarball.len(),
    ))
    .unwrap();
    index["plugins"][0].clone()
}

pub(crate) struct Published {
    pub(crate) statements: Vec<(String, String)>,
}

/// Serves a marketplace with these plugin versions (`stable` = the last one), `seq` and yanked versions.
pub(crate) fn publish_marketplace(fixture: &Fixture, versions: &[&str], seq: u64, yanked: &[&str]) -> Published {
    publish_marketplace_with(fixture, versions, seq, &with_reason(yanked, "broken"), None)
}

fn with_reason<'a>(versions: &[&'a str], reason: &'a str) -> Vec<(&'a str, &'a str)> {
    versions.iter().map(|version| (*version, reason)).collect()
}

/// [`publish_marketplace`] with each yanked version's own reason (`security:malware: ...` is malware).
pub(super) fn publish_marketplace_reasons(fixture: &Fixture, versions: &[&str], seq: u64, yanked: &[(&str, &str)]) {
    publish_marketplace_with(fixture, versions, seq, yanked, None);
}

/// Serves a marketplace whose plugin is only published as a pre-release, the way the experimental
/// plugins are: every stable version of `versions` is withdrawn, the head has no `stable` pointer
/// and its `beta` pointer is the last pre-release. The plain listing is empty; the pre-releases
/// are in the `beta` listing.
pub(crate) fn publish_prerelease_only(fixture: &Fixture, versions: &[&str], seq: u64) -> Published {
    let withdrawn: Vec<&str> = versions.iter().copied().filter(|version| !version.contains('-')).collect();
    let published = publish_marketplace_with(fixture, versions, seq, &with_reason(&withdrawn, "broken"), None);
    let prereleases: Vec<(String, String)> = versions
        .iter()
        .zip(&published.statements)
        .filter(|(version, _)| version.contains('-'))
        .map(|(_, statement)| statement.clone())
        .collect();
    serve_list(fixture, &[]);
    serve_list_at(fixture, "?limit=200&channel=beta", &prereleases);
    published
}

/// A head that pins and yanks one skill, and no plugin.
pub(super) fn publish_marketplace_with_skill(fixture: &Fixture, seq: u64, skill: &str, version: &str, reason: &str) {
    let head = format!(
        "{}\n",
        serde_json::json!({"schema": "graphrt.head/1", "seq": seq, "generated_at": "2026-12-01T00:00:00Z",
                           "expires_at": "2099-01-01T00:00:00Z", "plugins": {},
                           "skills": {skill: {"stable": null, "beta": null, "statements": {version: "0"},
                                              "yanked": {version: reason}, "deprecated": null}}})
    );
    let signature =
        sign_with_comment(head.as_bytes(), &format!("graphrt head seq={seq} sha256={}", sha_hex(head.as_bytes())));
    fixture.downloader.serve_raw(
        &format!("{MARKET}/v1/head"),
        serde_json::to_vec(&serde_json::json!({"head": head, "signature": signature})).unwrap(),
    );
}

/// [`publish_marketplace`] with a deprecation; every version's statement and tarball are served too.
fn publish_marketplace_with(
    fixture: &Fixture,
    versions: &[&str],
    seq: u64,
    yanked: &[(&str, &str)],
    deprecated: Option<&str>,
) -> Published {
    publish_marketplace_asking(fixture, versions, seq, yanked, deprecated, &[])
}

/// What one version's package asks for in its manifest, and what its signed catalog entry says
/// (`None`: the fixture's own permissions, so the entry leaves the rest out).
pub(super) struct PackageAsks<'a> {
    pub version: &'a str,
    pub manifest: serde_json::Value,
    pub entry: Option<serde_json::Value>,
}

/// [`publish_marketplace_with`] where the packages of some versions ask for other permissions.
pub(super) fn publish_marketplace_asking(
    fixture: &Fixture,
    versions: &[&str],
    seq: u64,
    yanked: &[(&str, &str)],
    deprecated: Option<&str>,
    asking: &[PackageAsks<'_>],
) -> Published {
    let mut pins = serde_json::Map::new();
    let mut statements = Vec::new();
    for version in versions {
        let asks = asking.iter().find(|asks| asks.version == *version);
        let tarball = tarball_asking(version, asks.map(|asks| &asks.manifest));
        let mut catalog_entry = entry_for(version, &tarball);
        if let Some(permissions) = asks.and_then(|asks| asks.entry.clone()) {
            catalog_entry["permissions"] = permissions;
        }
        let text = format!(
            "{}\n",
            serde_json::json!({"schema": "graphrt.release/1", "kind": "plugin", "name": PLUGIN, "version": version,
                               "channel": if version.contains('-') { "beta" } else { "stable" }, "published_at": "2026-12-01T00:00:00Z", "entry": catalog_entry})
        );
        let sha = sha_hex(text.as_bytes());
        let signature =
            sign_with_comment(text.as_bytes(), &format!("graphrt release plugin {PLUGIN}@{version} sha256={sha}"));
        pins.insert((*version).to_owned(), sha.into());
        fixture.downloader.serve_raw(
            &format!("{MARKET}/v1/plugins/{PLUGIN}/{version}"),
            serde_json::to_vec(&serde_json::json!({"statement": text, "signature": signature})).unwrap(),
        );
        fixture.downloader.serve_raw(&tarball_url_at(version), tarball);
        statements.push((text, signature));
    }
    let yanked: serde_json::Map<String, serde_json::Value> =
        yanked.iter().map(|(version, reason)| ((*version).to_owned(), (*reason).into())).collect();
    // A withdrawn version is never what a channel points at.
    let stable = versions.iter().rev().find(|version| !version.contains('-') && !yanked.contains_key(**version));
    let beta = versions.iter().rev().find(|version| version.contains('-'));
    let head = format!(
        "{}\n",
        serde_json::json!({"schema": "graphrt.head/1", "seq": seq, "generated_at": "2026-12-01T00:00:00Z",
                           "expires_at": "2099-01-01T00:00:00Z",
                           "plugins": {PLUGIN: {"stable": stable, "beta": beta, "statements": pins,
                                                "yanked": yanked, "deprecated": deprecated}},
                           "skills": {}})
    );
    let head_signature =
        sign_with_comment(head.as_bytes(), &format!("graphrt head seq={seq} sha256={}", sha_hex(head.as_bytes())));
    fixture.downloader.serve_raw(
        &format!("{MARKET}/v1/head"),
        serde_json::to_vec(&serde_json::json!({"head": head, "signature": head_signature})).unwrap(),
    );
    serve_list(fixture, &statements);
    fixture.downloader.serve_raw(&format!("{MARKET}/v1/skills?limit=200"), br#"{"items": []}"#.to_vec());
    Published { statements }
}

fn serve_list(fixture: &Fixture, statements: &[(String, String)]) {
    serve_list_at(fixture, "?limit=200", statements);
}

/// Serves `statements` as the plugin listing asked with `query` (`?limit=200&channel=beta`).
fn serve_list_at(fixture: &Fixture, query: &str, statements: &[(String, String)]) {
    let items: Vec<serde_json::Value> = statements
        .iter()
        .map(|(statement, signature)| serde_json::json!({"statement": statement, "signature": signature}))
        .collect();
    fixture.downloader.serve_raw(
        &format!("{MARKET}/v1/plugins{query}"),
        serde_json::to_vec(&serde_json::json!({"items": items})).unwrap(),
    );
}

pub(crate) fn marketplace_service(fixture: &Fixture) -> PluginService {
    fixture.restarted().with_marketplace(MARKET)
}

#[tokio::test]
async fn the_catalog_comes_from_the_marketplace_when_it_verifies() {
    let fixture = Fixture::new();
    fixture.publish("0.9.0", good_tarball());
    publish_marketplace(&fixture, &["0.9.0", "1.0.0"], 3, &[]);
    let service = marketplace_service(&fixture);

    let catalog = service.catalog(true).await.unwrap();

    assert!(!catalog.from_cache);
    assert_eq!(catalog.plugins.len(), 1);
    assert_eq!(catalog.plugins[0].version, "1.0.0", "the stable pointer, not the static index's 0.9.0");
    assert_eq!(fixture.downloader.request_count(CATALOG_URL), 0, "the static index is not needed");
}

#[tokio::test]
async fn an_unreachable_marketplace_falls_back_to_the_static_index() {
    let fixture = Fixture::new();
    fixture.publish("0.9.0", good_tarball());
    let service = marketplace_service(&fixture);

    let catalog = service.catalog(true).await.unwrap();

    assert!(!catalog.from_cache);
    assert_eq!(catalog.plugins[0].version, "0.9.0");
}

#[tokio::test]
async fn a_statement_that_does_not_verify_never_falls_back() {
    let fixture = Fixture::new();
    fixture.publish("0.9.0", good_tarball());
    let published = publish_marketplace(&fixture, &["1.0.0"], 3, &[]);
    let (text, signature) = &published.statements[0];
    serve_list(&fixture, &[(text.replace("Echoes", "Xchoes"), signature.clone())]);
    let service = marketplace_service(&fixture);

    let error = service.catalog(true).await.unwrap_err();

    assert!(error.to_string().contains("marketplace"), "{error}");
    assert_eq!(fixture.downloader.request_count(CATALOG_URL), 0);
}

#[tokio::test]
async fn an_older_head_is_refused_as_a_rollback() {
    let fixture = Fixture::new();
    publish_marketplace(&fixture, &["1.0.0"], 5, &[]);
    assert!(marketplace_service(&fixture).catalog(true).await.is_ok());

    publish_marketplace(&fixture, &["1.0.0"], 4, &[]);
    let catalog = marketplace_service(&fixture).catalog(true).await.unwrap();

    assert!(catalog.from_cache, "the saved copy is used");
    assert!(
        catalog.fetch_error.as_deref().is_some_and(|error| error.contains("rollback")),
        "{:?}",
        catalog.fetch_error
    );
}

#[tokio::test]
async fn a_yanked_version_is_never_offered() {
    let fixture = Fixture::new();
    publish_marketplace(&fixture, &["1.0.0"], 3, &["1.0.0"]);

    let catalog = marketplace_service(&fixture).catalog(true).await.unwrap();

    assert!(catalog.plugins.is_empty(), "{:?}", catalog.plugins);
}

/// The report that started this: `google-maps-scraper` and `whatsapp-web` have every stable
/// version withdrawn ("use the pre-release") and only a `beta` pointer. They were in no catalog,
/// so the builder said they do not exist and nothing could install them.
#[tokio::test]
async fn a_plugin_only_published_as_a_pre_release_is_offered_at_that_pre_release() {
    let fixture = Fixture::new();
    publish_prerelease_only(&fixture, &["0.3.0", "0.3.1-experimental.1"], 3);
    let service = marketplace_service(&fixture);

    let catalog = service.catalog(true).await.unwrap();

    assert!(!catalog.from_cache);
    assert_eq!(catalog.plugins.len(), 1, "{:?}", catalog.plugins);
    assert_eq!(catalog.plugins[0].version, "0.3.1-experimental.1");
    assert_eq!(fixture.downloader.request_count(&format!("{MARKET}/v1/plugins?limit=200&channel=beta")), 1);

    // It installs from the card like any other plugin, after the person's approval.
    service.install(PLUGIN, &echo_catalog_permissions()).await.unwrap();
    assert_eq!(service.installed(PLUGIN).unwrap().version, "0.3.1-experimental.1");

    // Offline it is still there: the saved copy holds its statement.
    fixture.downloader.forget(&format!("{MARKET}/v1/head"));
    let offline = marketplace_service(&fixture).catalog(false).await.unwrap();
    assert_eq!(offline.plugins[0].version, "0.3.1-experimental.1");
}

#[tokio::test]
async fn a_pre_release_of_a_plugin_that_has_a_stable_version_is_not_offered() {
    let fixture = Fixture::new();
    let published = publish_marketplace(&fixture, &["1.0.0", "1.1.0-beta.1"], 3, &[]);
    serve_list(&fixture, &published.statements[..1]);
    serve_list_at(&fixture, "?limit=200&channel=beta", &published.statements[1..]);

    let catalog = marketplace_service(&fixture).catalog(true).await.unwrap();

    assert_eq!(catalog.plugins[0].version, "1.0.0");
    assert_eq!(
        fixture.downloader.request_count(&format!("{MARKET}/v1/plugins?limit=200&channel=beta")),
        0,
        "no plugin is pre-release only, so the beta listing is not read"
    );
}

#[tokio::test]
async fn the_saved_marketplace_catalog_is_verified_again_offline() {
    let fixture = Fixture::new();
    publish_marketplace(&fixture, &["1.0.0"], 3, &[]);
    assert!(marketplace_service(&fixture).catalog(true).await.is_ok());
    for url in [format!("{MARKET}/v1/head"), format!("{MARKET}/v1/plugins?limit=200")] {
        fixture.downloader.forget(&url);
    }

    let catalog = marketplace_service(&fixture).catalog(true).await.unwrap();
    assert!(catalog.from_cache);
    assert_eq!(catalog.plugins[0].version, "1.0.0");

    // A saved copy changed on disk no longer verifies.
    let saved = fixture.app_data.path().join("plugin-catalog-marketplace.json");
    let text = std::fs::read_to_string(&saved).unwrap().replace("Echoes", "Xchoes");
    std::fs::write(&saved, text).unwrap();
    assert!(marketplace_service(&fixture).catalog(true).await.is_err());
}

#[tokio::test]
async fn a_marketplace_plugin_installs_from_its_verified_entry() {
    let fixture = Fixture::new();
    fixture.downloader.serve(TARBALL_URL, good_tarball());
    publish_marketplace(&fixture, &["1.0.0"], 3, &[]);
    let service = marketplace_service(&fixture);
    service.catalog(true).await.unwrap();

    let installed = service.install(PLUGIN, &echo_catalog_permissions()).await.unwrap();

    assert_eq!(installed.version, "1.0.0");
}

/// The app's own path against the live service: the real downloader, the built-in keys and
/// plugins.graphrt.com, installing a small plugin into a temporary folder.
#[tokio::test]
#[ignore = "live: reads plugins.graphrt.com and GitHub releases"]
async fn live_marketplace_catalog_and_install() {
    let app_data = tempfile::tempdir().unwrap();
    let db = Arc::new(Database::open_in_memory().unwrap());
    let config = PluginServiceConfig {
        app_data_dir: app_data.path().to_path_buf(),
        catalog_url: super::super::DEFAULT_CATALOG_URL.to_owned(),
        db,
        credentials: Arc::new(CredentialStore::in_memory()),
        node_runtime: Arc::new(NodeRuntime::new(app_data.path().to_path_buf())),
        downloader: Arc::new(super::super::download::HttpsDownloader::for_official_catalog().unwrap()),
        events: Arc::new(RecordedEvents::default()),
    };
    let service = PluginService::with_catalog_keys(config, super::super::catalog_signature::CatalogKeys::built_in())
        .with_marketplace(super::super::DEFAULT_MARKETPLACE_URL);

    let catalog = service.catalog(true).await.unwrap();
    assert!(!catalog.from_cache, "{:?}", catalog.fetch_error);
    assert!(catalog.plugins.len() > 100, "{}", catalog.plugins.len());
    assert!(app_data.path().join("plugin-catalog-marketplace.json").is_file(), "the marketplace was used");
    let entry = service.catalog_entry("open-meteo").await.unwrap();
    assert!(entry.icon_url.as_deref().is_some_and(|url| url.starts_with("https://plugins.graphrt.com/blobs/")));

    let installed = service
        .install("open-meteo", &super::super::models::PluginPermissions::from(&entry.permissions))
        .await
        .unwrap();
    println!("installed {} {} from the marketplace", installed.name, installed.version);
}

/// The experimental plugins against the live service: `google-maps-scraper` and `whatsapp-web`
/// have no stable version there (all withdrawn) and only a pre-release. They are in the catalog,
/// the search finds them for the "Maps to WhatsApp" template, their cards carry the risk, and one
/// installs into a temporary folder. No model is called.
#[tokio::test]
#[ignore = "live: reads plugins.graphrt.com and GitHub releases"]
async fn live_experimental_plugins_are_offered_found_and_installed() {
    let app_data = tempfile::tempdir().unwrap();
    let config = PluginServiceConfig {
        app_data_dir: app_data.path().to_path_buf(),
        catalog_url: super::super::DEFAULT_CATALOG_URL.to_owned(),
        db: Arc::new(Database::open_in_memory().unwrap()),
        credentials: Arc::new(CredentialStore::in_memory()),
        node_runtime: Arc::new(NodeRuntime::new(app_data.path().to_path_buf())),
        downloader: Arc::new(super::super::download::HttpsDownloader::for_official_catalog().unwrap()),
        events: Arc::new(RecordedEvents::default()),
    };
    let service = PluginService::with_catalog_keys(config, super::super::catalog_signature::CatalogKeys::built_in())
        .with_marketplace(super::super::DEFAULT_MARKETPLACE_URL);

    let catalog = service.catalog(true).await.unwrap();
    assert!(!catalog.from_cache, "{:?}", catalog.fetch_error);
    for name in ["google-maps-scraper", "whatsapp-web"] {
        let entry = service.catalog_entry(name).await.unwrap();
        println!("{name} {} status {:?} tos_risk {:?}", entry.version, entry.status, entry.tos_risk);
        assert!(entry.version.contains('-'), "{name} is offered at its pre-release, got {}", entry.version);
        assert_eq!(entry.status.as_deref(), Some("experimental"), "{name}");
    }
    // A plugin with a stable version is still offered at it, not at its pre-release.
    assert!(!service.catalog_entry("whatsapp-api").await.unwrap().version.contains('-'));

    let template: serde_json::Value =
        serde_json::from_str(include_str!("../../../../src/pages/new-agent/mapsWhatsAppTemplate.json")).unwrap();
    let outcome = service.search_plugins(template["prompt"].as_str().unwrap(), 8).await;
    let found: Vec<String> = outcome
        .hits
        .iter()
        .map(|hit| format!("{} {} {:?}", hit.name, hit.version.as_deref().unwrap_or("?"), hit.score))
        .collect();
    println!("search ({:?}): {found:#?}", outcome.source);
    assert_eq!(outcome.source, crate::plugins::plugin_search::SearchSource::Service);
    for name in ["google-maps-scraper", "whatsapp-web"] {
        assert!(outcome.hits.iter().any(|hit| hit.name == name), "{name} is not among {found:?}");
    }

    let flow = include_str!("../../../fixtures/flows/maps_whatsapp_outreach.yaml");
    let requirements = service.requirements(flow).unwrap();
    for requirement in &requirements {
        println!(
            "card {}: experimental {} tos {:?} desktop only {} note {:?} secrets {:?}",
            requirement.name,
            requirement.experimental,
            requirement.tos_risk,
            requirement.desktop_only,
            requirement.risk_note,
            requirement.permissions.secret_env
        );
        assert!(requirement.experimental && !requirement.installed, "{}", requirement.name);
    }
    assert_eq!(requirements.len(), 2);

    let entry = service.catalog_entry("google-maps-scraper").await.unwrap();
    let installed = service
        .install("google-maps-scraper", &super::super::models::PluginPermissions::from(&entry.permissions))
        .await
        .unwrap();
    println!("installed {} {} from the marketplace", installed.name, installed.version);
    assert_eq!(installed.version, entry.version);
}

/// The same with a marketplace that cannot be reached: the static index on GitHub is used.
#[tokio::test]
#[ignore = "live: reads plugins.graphrt.com and GitHub releases"]
async fn live_static_index_when_the_marketplace_is_down() {
    let app_data = tempfile::tempdir().unwrap();
    let db = Arc::new(Database::open_in_memory().unwrap());
    let config = PluginServiceConfig {
        app_data_dir: app_data.path().to_path_buf(),
        catalog_url: super::super::DEFAULT_CATALOG_URL.to_owned(),
        db,
        credentials: Arc::new(CredentialStore::in_memory()),
        node_runtime: Arc::new(NodeRuntime::new(app_data.path().to_path_buf())),
        downloader: Arc::new(super::super::download::HttpsDownloader::for_official_catalog().unwrap()),
        events: Arc::new(RecordedEvents::default()),
    };
    let service = PluginService::with_catalog_keys(config, super::super::catalog_signature::CatalogKeys::built_in())
        .with_marketplace("https://marketplace.invalid");

    let catalog = service.catalog(true).await.unwrap();
    assert!(!catalog.from_cache, "{:?}", catalog.fetch_error);
    assert!(catalog.plugins.len() > 100, "{}", catalog.plugins.len());
    assert!(!app_data.path().join("plugin-catalog-marketplace.json").exists(), "the static index was used");
    let entry = service.catalog_entry("open-meteo").await.unwrap();

    let installed = service
        .install("open-meteo", &super::super::models::PluginPermissions::from(&entry.permissions))
        .await
        .unwrap();
    println!("installed {} {} from the static index", installed.name, installed.version);
}

#[tokio::test]
async fn versions_list_earlier_beta_and_withdrawn_ones() {
    let fixture = Fixture::new();
    publish_marketplace(&fixture, &["0.9.0", "1.0.0", "1.1.0-beta.1"], 3, &["0.9.0"]);
    let service = marketplace_service(&fixture);
    service.catalog(true).await.unwrap();

    let versions = service.plugin_versions(PLUGIN).await.unwrap();

    let summary: Vec<(String, String, bool, bool, bool)> = versions
        .iter()
        .map(|info| (info.version.clone(), info.channel.clone(), info.yanked.is_some(), info.latest, info.latest_beta))
        .collect();
    assert_eq!(
        summary,
        [
            ("1.1.0-beta.1".into(), "beta".into(), false, false, true),
            ("1.0.0".into(), "stable".into(), false, true, false),
            ("0.9.0".into(), "stable".into(), true, false, false),
        ]
    );
}

#[tokio::test]
async fn an_earlier_or_beta_version_installs_and_a_withdrawn_one_is_refused() {
    let fixture = Fixture::new();
    publish_marketplace(&fixture, &["0.9.0", "0.9.5", "1.0.0", "1.1.0-beta.1"], 3, &["0.9.0"]);
    let service = marketplace_service(&fixture);
    service.catalog(true).await.unwrap();

    let earlier = service.install_version(PLUGIN, "0.9.5", &echo_catalog_permissions()).await.unwrap();
    assert_eq!(earlier.version, "0.9.5");
    let beta = service.install_version(PLUGIN, "1.1.0-beta.1", &echo_catalog_permissions()).await.unwrap();
    assert_eq!(beta.version, "1.1.0-beta.1");

    let error = service.install_version(PLUGIN, "0.9.0", &echo_catalog_permissions()).await.unwrap_err();
    assert!(matches!(&error, AppError::InvalidInput(message) if message.contains("yanked")), "{error}");
    let error = service.install_version(PLUGIN, "5.0.0", &echo_catalog_permissions()).await.unwrap_err();
    assert!(matches!(error, AppError::NotFound(_)), "{error}");
}

#[tokio::test]
async fn an_installed_version_that_is_withdrawn_and_a_deprecated_plugin_are_flagged() {
    let fixture = Fixture::new();
    publish_marketplace(&fixture, &["0.9.0", "1.0.0"], 3, &[]);
    let service = marketplace_service(&fixture);
    service.catalog(true).await.unwrap();
    service.install_version(PLUGIN, "0.9.0", &echo_catalog_permissions()).await.unwrap();

    publish_marketplace_with(&fixture, &["0.9.0", "1.0.0"], 4, &[("0.9.0", "broken")], Some("Use another echo plugin"));
    let catalog = service.catalog(true).await.unwrap();

    let entry = catalog.plugins.iter().find(|plugin| plugin.name == PLUGIN).unwrap();
    assert_eq!(entry.installed_version.as_deref(), Some("0.9.0"));
    assert_eq!(entry.installed_version_yanked.as_deref(), Some("broken"));
    assert_eq!(entry.deprecated.as_deref(), Some("Use another echo plugin"));
    assert!(entry.other_versions);
    assert!(entry.update_available, "the withdrawn version can be updated to 1.0.0");
}

#[tokio::test]
async fn search_uses_the_marketplace_ranking_and_is_empty_offline() {
    let fixture = Fixture::new();
    let service = marketplace_service(&fixture);
    fixture.downloader.serve_raw(
        &format!("{MARKET}/v1/plugins?limit=200&q=echo%20text"),
        br#"{"items": [{"name": "fixture-echo"}, {"name": "other"}]}"#.to_vec(),
    );

    assert_eq!(service.search_catalog_names("echo text").await, ["fixture-echo", "other"]);
    assert!(service.search_catalog_names("nothing served").await.is_empty());
    assert!(service.search_catalog_names("  ").await.is_empty());
}

/// The live service in two steps over one app data folder (`GRAPHRT_LIVE_APP_DATA`): `install`
/// installs todoist's beta from the Versions list; `yanked`, run after that beta was yanked in
/// marketplace-state.json, checks the withdrawn notice and that it cannot be installed again.
#[tokio::test]
#[ignore = "live: plugins.graphrt.com, GRAPHRT_LIVE_APP_DATA and GRAPHRT_LIVE_STEP=install|yanked"]
async fn live_beta_and_yank() {
    let app_data = std::path::PathBuf::from(std::env::var("GRAPHRT_LIVE_APP_DATA").unwrap());
    std::fs::create_dir_all(&app_data).unwrap();
    let step = std::env::var("GRAPHRT_LIVE_STEP").unwrap();
    let config = PluginServiceConfig {
        app_data_dir: app_data.clone(),
        catalog_url: super::super::DEFAULT_CATALOG_URL.to_owned(),
        db: Arc::new(Database::open(&app_data.join("live.db")).unwrap()),
        credentials: Arc::new(CredentialStore::in_memory()),
        node_runtime: Arc::new(NodeRuntime::new(app_data.clone())),
        downloader: Arc::new(super::super::download::HttpsDownloader::for_official_catalog().unwrap()),
        events: Arc::new(RecordedEvents::default()),
    };
    let service = PluginService::with_catalog_keys(config, super::super::catalog_signature::CatalogKeys::built_in())
        .with_marketplace(super::super::DEFAULT_MARKETPLACE_URL);
    let catalog = service.catalog(true).await.unwrap();
    let entry = catalog.plugins.iter().find(|plugin| plugin.name == "todoist").unwrap().clone();
    let versions = service.plugin_versions("todoist").await.unwrap();
    println!("catalog todoist {} installed {:?}; versions {versions:?}", entry.version, entry.installed_version);
    let beta = versions.iter().find(|info| info.channel == "beta").unwrap().version.clone();
    match step.as_str() {
        "install" => {
            assert_eq!(entry.version, "0.2.0", "the catalog offers the stable version");
            let installed = service.install_version("todoist", &beta, &entry.permissions).await.unwrap();
            println!("installed {} {}", installed.name, installed.version);
        }
        "yanked" => {
            assert_eq!(entry.installed_version.as_deref(), Some(beta.as_str()));
            println!("withdrawn notice: {:?}", entry.installed_version_yanked);
            assert!(entry.installed_version_yanked.is_some());
            let error = service.install_version("todoist", &beta, &entry.permissions).await.unwrap_err();
            println!("install of the withdrawn beta refused: {error}");
            let updated = service.update("todoist", None).await.unwrap();
            println!("updated to {}", updated.version);
            assert_eq!(updated.version, "0.2.0");
        }
        other => panic!("unknown step {other}"),
    }
}

#[tokio::test]
async fn download_counts_come_from_the_marketplace_statistics_when_there_are_some() {
    let fixture = Fixture::new();
    publish_marketplace(&fixture, &["1.0.0"], 3, &[]);
    let service = marketplace_service(&fixture);
    let catalog = service.catalog(true).await.unwrap();
    assert_eq!(catalog.plugins[0].downloads, None, "no statistics yet");

    fixture.downloader.serve_raw(
        &format!("{MARKET}/v1/stats"),
        br#"{"plugins": {"fixture-echo": {"total": 1234, "last_7_days": 5, "last_30_days": 40}, "other": null}}"#
            .to_vec(),
    );
    let catalog = service.catalog(true).await.unwrap();
    let downloads = catalog.plugins[0].downloads.clone().unwrap();
    assert_eq!((downloads.total, downloads.last30_days), (1234, 40));
}

#[test]
fn publisher_slugs_come_from_the_marketplace_and_official_plugins_are_graphrt() {
    let plugin = |fields: serde_json::Value| -> super::super::models::CatalogPlugin {
        let mut value = entry("1.0.0");
        for (key, field) in fields.as_object().unwrap() {
            value[key] = field.clone();
        }
        serde_json::from_value(value).unwrap()
    };
    let slug = |fields| super::super::catalog::publisher_slug_of(&plugin(fields));
    assert_eq!(slug(serde_json::json!({})).as_deref(), Some("graphrt"));
    assert_eq!(slug(serde_json::json!({"source": "community", "publisher_slug": "acme"})).as_deref(), Some("acme"));
    assert_eq!(slug(serde_json::json!({"source": "community"})), None, "a GitHub community plugin has no page");
    assert_eq!(
        slug(serde_json::json!({"source": "community", "publisher_slug": "graphrt"})),
        None,
        "nobody else is graphrt"
    );
    assert_eq!(slug(serde_json::json!({"source": "community", "publisher_slug": "Bad Slug"})), None);
}
