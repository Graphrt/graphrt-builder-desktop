//! Per-platform builds of catalog plugins (`platforms` in a catalog entry). A plugin with
//! native npm dependencies publishes one tarball per platform, keyed Node style
//! (`<os>-<arch>`, e.g. `linux-x64`, `darwin-arm64`, `win32-x64`). Its top-level tarball
//! stays for older readers and is never installed by this app when `platforms` is there.

use std::collections::BTreeMap;

use serde::Deserialize;

use super::catalog::is_sha256_hex;
use super::download::require_https;
use super::models::{CatalogPlatformBuild, CatalogPlugin};
use crate::error::{AppError, AppResult};

/// The Node style platform key for a Rust `std::env::consts::OS` and `ARCH`
/// (`macos`/`aarch64` is `darwin-arm64`). An OS or architecture Node has no other name
/// for is kept as Rust names it, so it simply matches no build.
pub(super) fn platform_key(os: &str, arch: &str) -> String {
    let os = match os {
        "macos" => "darwin",
        "windows" => "win32",
        other => other,
    };
    let arch = match arch {
        "x86_64" => "x64",
        "aarch64" => "arm64",
        other => other,
    };
    format!("{os}-{arch}")
}

/// The platform key of this computer, e.g. `linux-x64`.
pub(super) fn current_platform_key() -> String {
    platform_key(std::env::consts::OS, std::env::consts::ARCH)
}

/// What to download for an install: the tarball, its checksum and its size.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) struct InstallArtifact<'a> {
    pub tarball_url: &'a str,
    pub sha256: &'a str,
    pub size_bytes: u64,
}

/// The tarball of `plugin` to install on `platform`: its build for `platform` when the
/// entry has `platforms`, else the top-level tarball.
///
/// # Errors
/// `InvalidInput` naming the platform and the builds there are, when the entry has
/// `platforms` without one for `platform` (the top-level tarball is never used then).
pub(super) fn install_artifact<'a>(plugin: &'a CatalogPlugin, platform: &str) -> AppResult<InstallArtifact<'a>> {
    let Some(builds) = &plugin.platforms else {
        return Ok(InstallArtifact {
            tarball_url: &plugin.tarball_url,
            sha256: &plugin.sha256,
            size_bytes: plugin.size_bytes,
        });
    };
    match builds.get(platform) {
        Some(build) => {
            Ok(InstallArtifact { tarball_url: &build.tarball_url, sha256: &build.sha256, size_bytes: build.size_bytes })
        }
        None => {
            let available = if builds.is_empty() {
                "none".to_owned()
            } else {
                builds.keys().map(String::as_str).collect::<Vec<_>>().join(", ")
            };
            Err(AppError::InvalidInput(format!(
                "{} {} has no build for {platform} (builds: {available})",
                plugin.name, plugin.version
            )))
        }
    }
}

/// Reads `platforms` leniently: missing or `null` is `None`; an object keeps the builds it
/// can read (others dropped, logged); any other value is an empty map, so the entry is
/// refused on every platform instead of falling back to its top-level tarball.
pub(super) fn lenient_platforms<'de, D>(
    deserializer: D,
) -> Result<Option<BTreeMap<String, CatalogPlatformBuild>>, D::Error>
where
    D: serde::Deserializer<'de>,
{
    let builds = match serde_json::Value::deserialize(deserializer)? {
        serde_json::Value::Null => return Ok(None),
        serde_json::Value::Object(builds) => builds,
        _ => {
            log::warn!("a catalog entry's platforms is not an object; it has no build for any platform");
            return Ok(Some(BTreeMap::new()));
        }
    };
    let readable = builds
        .into_iter()
        .filter_map(|(platform, build)| match serde_json::from_value::<CatalogPlatformBuild>(build) {
            Ok(build) => Some((platform, build)),
            Err(error) => {
                log::warn!("ignoring the catalog build for {platform}: {error}");
                None
            }
        })
        .collect();
    Ok(Some(readable))
}

/// Drops builds with a non-https tarball or a malformed checksum (logged); the entry stays
/// listed and simply has no build for that platform.
pub(super) fn clean_platform_builds(plugin: &mut CatalogPlugin) {
    let Some(builds) = &mut plugin.platforms else { return };
    builds.retain(|platform, build| {
        let problem = if let Err(error) = require_https(&build.tarball_url) {
            Some(error.to_string())
        } else if !is_sha256_hex(&build.sha256) {
            Some("sha256 is not 64 hex characters".to_owned())
        } else {
            None
        };
        if let Some(problem) = &problem {
            log::warn!("ignoring the {platform} build of catalog entry `{}`: {problem}", plugin.name);
        }
        problem.is_none()
    });
}

/// Drops builds whose tarball is not under `prefix` (logged), like the top-level tarball
/// (see `catalog::restrict_asset_urls`).
pub(super) fn restrict_platform_builds(plugin: &mut CatalogPlugin, prefixes: &[String]) {
    let Some(builds) = &mut plugin.platforms else { return };
    let prefix = super::catalog::AssetPrefixes(prefixes);
    builds.retain(|platform, build| {
        let allowed = prefix.allows(&build.tarball_url);
        if !allowed {
            log::warn!("ignoring the {platform} build of catalog entry `{}`: it is not under {prefix}", plugin.name);
        }
        allowed
    });
}

#[cfg(test)]
mod tests {
    use super::{install_artifact, platform_key, InstallArtifact};
    use crate::error::AppError;
    use crate::plugins::catalog::{parse_catalog, parse_catalog_v2, restrict_asset_urls};
    use crate::plugins::models::CatalogIndex;

    const PREFIX: &str = "https://plugins.example.test/";

    fn build(platform: &str, size_bytes: u64) -> serde_json::Value {
        serde_json::json!({
            "tarball_url": format!("{PREFIX}duckdb-0.1.1-{platform}.tar.gz"),
            "sha256": "b".repeat(64),
            "size_bytes": size_bytes
        })
    }

    fn catalog(schema: u32, platforms: Option<serde_json::Value>) -> Vec<u8> {
        let mut entry = serde_json::json!({
            "name": "duckdb", "version": "0.1.1",
            "tarball_url": format!("{PREFIX}duckdb-0.1.1-linux-x64.tar.gz"), "sha256": "a".repeat(64),
            "size_bytes": 25
        });
        if let Some(platforms) = platforms {
            entry["platforms"] = platforms;
        }
        serde_json::to_vec(&serde_json::json!({ "schema": schema, "plugins": [entry] })).unwrap()
    }

    fn platform_keys(index: &CatalogIndex) -> Option<Vec<&str>> {
        index.plugins[0].platforms.as_ref().map(|builds| builds.keys().map(String::as_str).collect())
    }

    #[test]
    fn rust_platform_names_map_to_node_keys() {
        assert_eq!(platform_key("linux", "x86_64"), "linux-x64");
        assert_eq!(platform_key("linux", "aarch64"), "linux-arm64");
        assert_eq!(platform_key("macos", "aarch64"), "darwin-arm64");
        assert_eq!(platform_key("macos", "x86_64"), "darwin-x64");
        assert_eq!(platform_key("windows", "x86_64"), "win32-x64");
        assert_eq!(platform_key("freebsd", "riscv64"), "freebsd-riscv64", "unknown names stay as Rust names them");
    }

    #[test]
    fn entries_without_platforms_install_the_top_level_tarball() {
        let index = parse_catalog(&catalog(1, None)).unwrap();
        assert_eq!(platform_keys(&index), None);
        let artifact = install_artifact(&index.plugins[0], "linux-arm64").unwrap();
        assert_eq!(
            artifact,
            InstallArtifact {
                tarball_url: "https://plugins.example.test/duckdb-0.1.1-linux-x64.tar.gz",
                sha256: &"a".repeat(64),
                size_bytes: 25
            }
        );
    }

    #[test]
    fn the_running_platform_build_is_chosen() {
        let platforms =
            serde_json::json!({ "linux-x64": build("linux-x64", 1), "darwin-arm64": build("darwin-arm64", 2) });
        for schema in [1, 2] {
            let bytes = catalog(schema, Some(platforms.clone()));
            let index = if schema == 1 { parse_catalog(&bytes) } else { parse_catalog_v2(&bytes) }.unwrap();
            assert_eq!(platform_keys(&index), Some(vec!["darwin-arm64", "linux-x64"]));
            let artifact = install_artifact(&index.plugins[0], "darwin-arm64").unwrap();
            assert_eq!(artifact.tarball_url, "https://plugins.example.test/duckdb-0.1.1-darwin-arm64.tar.gz");
            assert_eq!((artifact.sha256, artifact.size_bytes), ("b".repeat(64).as_str(), 2));
        }
    }

    #[test]
    fn a_missing_platform_is_refused_naming_the_builds() {
        let platforms =
            serde_json::json!({ "linux-x64": build("linux-x64", 1), "darwin-arm64": build("darwin-arm64", 2) });
        let index = parse_catalog(&catalog(1, Some(platforms))).unwrap();
        let error = install_artifact(&index.plugins[0], "linux-arm64").unwrap_err();
        assert!(matches!(&error, AppError::InvalidInput(_)));
        assert!(
            error.to_string().contains("duckdb 0.1.1 has no build for linux-arm64 (builds: darwin-arm64, linux-x64)"),
            "{error}"
        );
    }

    #[test]
    fn invalid_builds_are_dropped_and_never_fall_back_to_the_top_level_tarball() {
        let platforms = serde_json::json!({
            "linux-x64": build("linux-x64", 1),
            "linux-arm64": { "tarball_url": "http://plugins.example.test/x.tar.gz", "sha256": "b".repeat(64) },
            "darwin-arm64": { "tarball_url": format!("{PREFIX}d.tar.gz"), "sha256": "short" },
            "darwin-x64": { "sha256": "b".repeat(64) },
            "win32-x64": { "tarball_url": "https://evil.test/w.tar.gz", "sha256": "b".repeat(64) }
        });
        let mut index = parse_catalog(&catalog(1, Some(platforms))).unwrap();
        restrict_asset_urls(&mut index, &[PREFIX.to_owned()]);
        assert_eq!(platform_keys(&index), Some(vec!["linux-x64"]));
        let error = install_artifact(&index.plugins[0], "win32-x64").unwrap_err();
        assert!(error.to_string().contains("has no build for win32-x64 (builds: linux-x64)"), "{error}");

        let unreadable = parse_catalog(&catalog(1, Some(serde_json::json!("linux-x64")))).unwrap();
        assert_eq!(platform_keys(&unreadable), Some(vec![]));
        let error = install_artifact(&unreadable.plugins[0], "linux-x64").unwrap_err();
        assert!(error.to_string().contains("has no build for linux-x64 (builds: none)"), "{error}");

        let null = parse_catalog(&catalog(1, Some(serde_json::Value::Null))).unwrap();
        assert_eq!(platform_keys(&null), None, "null means no platforms");
    }
}
