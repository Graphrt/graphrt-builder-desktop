//! Catalog entries with per-platform builds (`platforms`): the running platform's build is
//! downloaded and checked like any tarball, and a platform without a build is refused
//! before anything is downloaded, never falling back to the top-level tarball.

use super::*;
use crate::plugins::platforms::current_platform_key;

const PLATFORM_TARBALL_URL: &str = "https://plugins.example.test/fixture-echo-1.0.0-platform.tar.gz";

impl Fixture {
    /// Serves a catalog whose top-level tarball is broken and whose `platforms` has
    /// `tarball` under `platform` (plus an unrelated build), with its real checksum.
    fn publish_platform_build(&self, platform: &str, tarball: Vec<u8>) {
        let sha = super::super::archive::sha256_hex(&tarball);
        let broken = b"not the build for this computer".to_vec();
        let broken_sha = super::super::archive::sha256_hex(&broken);
        let mut catalog: serde_json::Value =
            serde_json::from_slice(&catalog_json("1.0.0", TARBALL_URL, &broken_sha, broken.len())).unwrap();
        catalog["plugins"][0]["platforms"] = serde_json::json!({
            platform: { "tarball_url": PLATFORM_TARBALL_URL, "sha256": sha, "size_bytes": tarball.len() },
            "plan9-mips": { "tarball_url": TARBALL_URL, "sha256": broken_sha, "size_bytes": broken.len() }
        });
        self.downloader.serve(CATALOG_URL, serde_json::to_vec(&catalog).unwrap());
        self.downloader.serve(TARBALL_URL, broken);
        self.downloader.serve(PLATFORM_TARBALL_URL, tarball);
    }
}

#[tokio::test]
async fn the_build_for_this_platform_is_installed() {
    let fixture = Fixture::new();
    fixture.publish_platform_build(&current_platform_key(), good_tarball());

    let installed = fixture.service.install(PLUGIN, &echo_catalog_permissions()).await.unwrap();

    assert_eq!(installed.version, "1.0.0");
    assert_eq!(fixture.downloader.request_count(PLATFORM_TARBALL_URL), 1);
    assert_eq!(fixture.downloader.request_count(TARBALL_URL), 0, "the top-level tarball is never used");
}

#[tokio::test]
async fn the_build_for_this_platform_is_checked_like_any_tarball() {
    let fixture = Fixture::new();
    fixture.publish_platform_build(&current_platform_key(), good_tarball());
    fixture.downloader.serve(PLATFORM_TARBALL_URL, b"tampered".to_vec());

    let result = fixture.service.install(PLUGIN, &echo_catalog_permissions()).await;

    assert!(matches!(result, Err(AppError::InvalidInput(_))), "{result:?}");
    assert_nothing_installed(&fixture);
}

#[tokio::test]
async fn a_platform_without_a_build_is_refused_before_any_download() {
    let fixture = Fixture::new();
    fixture.publish_platform_build("plan9-arm", good_tarball());

    let result = fixture.service.install(PLUGIN, &echo_catalog_permissions()).await;

    let Err(AppError::InvalidInput(message)) = result else { panic!("expected a refusal, got {result:?}") };
    let platform = current_platform_key();
    assert_eq!(message, format!("{PLUGIN} 1.0.0 has no build for {platform} (builds: plan9-arm, plan9-mips)"));
    assert_eq!(fixture.downloader.request_count(PLATFORM_TARBALL_URL), 0);
    assert_eq!(fixture.downloader.request_count(TARBALL_URL), 0);
    assert_nothing_installed(&fixture);
}
