//! A version picked from the Versions list is installed with its own permissions: a package that
//! asks for more than was approved is refused with everything it asks for (so the screen can show
//! the full list and ask again), also when its catalog entry leaves part of the manifest out, and
//! nothing beyond the approved list is ever installed.

use super::marketplace::{marketplace_service, publish_marketplace_asking, PackageAsks};
use super::*;
use crate::plugins::models::{PermissionRefusal, PermissionRefusalReason, PluginPermissions};

const BETA: &str = "1.1.0-beta.1";
const EXTRA_SETTING: &str = "FIXTURE_ECHO_EXTRA";
const EXTRA_HOST: &str = "api.echo.test";

/// What the beta's package asks for, in the manifest's own form.
fn wider_manifest() -> serde_json::Value {
    serde_json::json!({ "network": true, "secrets": true, "env": ["FIXTURE_ECHO_TOKEN", EXTRA_SETTING], "domains": [EXTRA_HOST] })
}

/// [`wider_manifest`] as the app reads it.
fn wider_permissions() -> PluginPermissions {
    PluginPermissions {
        network: true,
        secrets: true,
        env: vec!["FIXTURE_ECHO_TOKEN".into(), EXTRA_SETTING.into()],
        domains: vec![EXTRA_HOST.into()],
        ..Default::default()
    }
}

/// A marketplace with 0.9.5, 1.0.0 and a beta whose package asks for [`wider_manifest`]. With
/// `entry_says_all` its signed catalog entry says so too; without, the entry keeps the older list.
fn marketplace_with_wider_beta(entry_says_all: bool) -> (Fixture, PluginService) {
    let fixture = Fixture::new();
    let asks = PackageAsks { version: BETA, manifest: wider_manifest(), entry: entry_says_all.then(wider_manifest) };
    publish_marketplace_asking(&fixture, &["0.9.5", "1.0.0", BETA], 3, &[], None, &[asks]);
    let service = marketplace_service(&fixture);
    (fixture, service)
}

fn refusal(error: AppError) -> PermissionRefusal {
    match error {
        AppError::PluginAsksForMore(refusal) => *refusal,
        other => panic!("expected a refusal that says what the package asks for, got {other:?}"),
    }
}

#[tokio::test]
async fn a_chosen_version_that_asks_for_more_than_the_installed_one_installs_once_everything_is_approved() {
    let (_fixture, service) = marketplace_with_wider_beta(true);
    service.catalog(true).await.unwrap();
    let installed = service.install_version(PLUGIN, "1.0.0", &echo_catalog_permissions()).await.unwrap();

    let refused = service.install_version(PLUGIN, BETA, &installed.permissions).await.unwrap_err();

    let refused = refusal(refused);
    assert_eq!((refused.plugin.as_str(), refused.version.as_str()), (PLUGIN, BETA));
    assert_eq!(refused.requested, wider_permissions(), "the full list, not only the new part");
    assert_eq!(service.installed(PLUGIN).unwrap().version, "1.0.0", "nothing changed");

    let switched = service.install_version(PLUGIN, BETA, &refused.requested).await.unwrap();
    assert_eq!(switched.version, BETA);
    assert_eq!(switched.permissions, wider_permissions());
}

#[tokio::test]
async fn an_entry_that_leaves_part_of_the_manifest_out_is_refused_with_the_whole_manifest_and_then_installs() {
    let (_fixture, service) = marketplace_with_wider_beta(false);
    service.catalog(true).await.unwrap();
    service.install_version(PLUGIN, "1.0.0", &echo_catalog_permissions()).await.unwrap();
    let entry = service.marketplace_entry(PLUGIN, BETA).await.unwrap();
    let listed = PluginPermissions::from(&entry.permissions);
    assert_eq!(listed, echo_catalog_permissions(), "the entry hides the new setting and web site");

    let refused = refusal(service.install_version(PLUGIN, BETA, &listed).await.unwrap_err());

    assert_eq!(refused.requested, wider_permissions());
    let message = refused.message();
    assert!(message.contains(EXTRA_SETTING) && message.contains(EXTRA_HOST), "{message}");
    assert_eq!(service.installed(PLUGIN).unwrap().version, "1.0.0");
    let installed = service.install_version(PLUGIN, BETA, &refused.requested).await.unwrap();
    assert_eq!(installed.version, BETA);
}

#[tokio::test]
async fn an_approved_list_shorter_than_the_package_asks_for_is_refused_and_nothing_changes() {
    let (fixture, service) = marketplace_with_wider_beta(true);
    service.catalog(true).await.unwrap();
    service.install_version(PLUGIN, "1.0.0", &echo_catalog_permissions()).await.unwrap();
    let without_the_web_site = PluginPermissions { domains: Vec::new(), ..wider_permissions() };

    let refused = refusal(service.install_version(PLUGIN, BETA, &without_the_web_site).await.unwrap_err());

    assert_eq!(refused.requested, wider_permissions());
    assert!(refused.message().contains(EXTRA_HOST) && !refused.message().contains(EXTRA_SETTING));
    assert_eq!(service.installed(PLUGIN).unwrap().version, "1.0.0");
    assert_eq!(fixture.plugin_folder_entries(), [PLUGIN], "no staging folder is left behind");
}

#[tokio::test]
async fn a_first_install_from_the_versions_list_is_refused_until_everything_it_asks_for_is_approved() {
    let (fixture, service) = marketplace_with_wider_beta(false);
    service.catalog(true).await.unwrap();

    let refused = refusal(service.install_version(PLUGIN, BETA, &PluginPermissions::default()).await.unwrap_err());

    assert_eq!(refused.requested, wider_permissions());
    assert_eq!(refused.reason, PermissionRefusalReason::BeyondApproval);
    assert!(service.list_installed().unwrap().is_empty());
    assert_eq!(fixture.plugin_folder_entries(), Vec::<String>::new());
    let installed = service.install_version(PLUGIN, BETA, &refused.requested).await.unwrap();
    assert_eq!((installed.version.as_str(), installed.trusted), (BETA, false));
}

#[tokio::test]
async fn going_back_to_an_older_version_that_asks_for_less_needs_no_new_approval() {
    let (_fixture, service) = marketplace_with_wider_beta(true);
    service.catalog(true).await.unwrap();
    let beta = service.install_version(PLUGIN, BETA, &wider_permissions()).await.unwrap();

    let older = service.install_version(PLUGIN, "0.9.5", &beta.permissions).await.unwrap();

    assert_eq!(older.version, "0.9.5");
    assert_eq!(older.permissions, echo_catalog_permissions());
}

#[tokio::test]
async fn the_refusal_reaches_the_screen_with_everything_the_package_asks_for() {
    let (_fixture, service) = marketplace_with_wider_beta(false);
    service.catalog(true).await.unwrap();

    let error = service.install_version(PLUGIN, BETA, &echo_catalog_permissions()).await.unwrap_err();

    let sent = serde_json::to_value(&error).unwrap();
    assert_eq!(sent["code"], "plugin_asks_for_more");
    assert_eq!(sent["details"]["plugin"], PLUGIN);
    assert_eq!(sent["details"]["version"], BETA);
    let requested: PluginPermissions = serde_json::from_value(sent["details"]["requested"].clone()).unwrap();
    assert_eq!(requested, wider_permissions(), "the screen can send it back as the approval");
}

#[tokio::test]
async fn looking_at_a_version_never_installs_and_says_everything_its_package_asks_for() {
    let (fixture, service) = marketplace_with_wider_beta(false);
    service.catalog(true).await.unwrap();

    // A first install, and a version that asks for nothing the installed one lacks: both only looked at.
    let first = refusal(service.look_at_version(PLUGIN, BETA).await.unwrap_err());
    assert_eq!(first.requested, wider_permissions());
    assert_eq!(first.reason, PermissionRefusalReason::OnlyLooked);
    assert!(service.list_installed().unwrap().is_empty());
    assert_eq!(fixture.plugin_folder_entries(), Vec::<String>::new());

    service.install_version(PLUGIN, BETA, &wider_permissions()).await.unwrap();
    let older = refusal(service.look_at_version(PLUGIN, "0.9.5").await.unwrap_err());
    assert_eq!(older.requested, echo_catalog_permissions());
    assert_eq!(service.installed(PLUGIN).unwrap().version, BETA, "nothing changed");

    let withdrawn_or_unknown = service.look_at_version(PLUGIN, "5.0.0").await.unwrap_err();
    assert!(matches!(withdrawn_or_unknown, AppError::NotFound(_)), "{withdrawn_or_unknown}");
}
