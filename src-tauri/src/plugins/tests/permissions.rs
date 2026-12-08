//! What a plugin asks for, and what an update adds: hosts, folders, programs and secrets as well
//! as settings.

use serde_json::json;

use crate::plugins::models::{CatalogPermissions, PluginPermissions};

fn declared(value: serde_json::Value) -> PluginPermissions {
    let permissions: graphrt_plugin::Permissions = serde_json::from_value(value).unwrap();
    PluginPermissions::from(&permissions)
}

#[test]
fn a_manifest_that_declares_hosts_folders_and_programs_is_read() {
    let permissions = declared(json!({
        "env": ["ACME_API_KEY"],
        "secret_names": ["acme_token"],
        "domains": ["api.acme.com", "*.cdn.acme.com"],
        "fs": { "read": ["data"], "write": ["/var/lib/acme"] },
        "exec": ["git"]
    }));
    assert_eq!(permissions.domains, ["api.acme.com", "*.cdn.acme.com"]);
    assert_eq!(permissions.read_folders, ["data"]);
    assert_eq!(permissions.write_folders, ["/var/lib/acme"]);
    assert_eq!(permissions.programs, ["git"]);
    assert!(!permissions.any_program);
    assert_eq!(permissions.secret_names, ["acme_token"]);
    assert!(declared(json!({ "exec": true })).any_program);
    assert!(declared(json!({ "exec": false })).programs.is_empty());
}

#[test]
fn a_catalog_entry_says_the_same_as_the_manifest() {
    let wire = json!({
        "network": true,
        "domains": ["api.acme.com"],
        "fs": { "read": ["data"] },
        "exec": ["git"]
    });
    let from_catalog = PluginPermissions::from(&serde_json::from_value::<CatalogPermissions>(wire.clone()).unwrap());
    assert_eq!(from_catalog, declared(wire));
    let any = serde_json::from_value::<CatalogPermissions>(json!({ "exec": true })).unwrap();
    assert!(PluginPermissions::from(&any).any_program);
}

#[test]
fn an_older_catalog_without_the_new_fields_still_reads() {
    let old = serde_json::from_value::<CatalogPermissions>(json!({ "network": true, "secrets": false, "env": ["A"] }))
        .unwrap();
    let permissions = PluginPermissions::from(&old);
    assert!(permissions.network && permissions.env == ["A"]);
    assert!(permissions.domains.is_empty() && !permissions.any_program);
    let stored: PluginPermissions =
        serde_json::from_value(json!({ "network": true, "secrets": false, "env": [] })).unwrap();
    assert!(stored.domains.is_empty());
}

#[test]
fn a_new_host_a_wider_program_or_a_new_folder_is_more_but_dropping_one_is_not() {
    let installed = declared(json!({ "domains": ["api.acme.com"], "fs": { "write": ["out"] }, "exec": ["git"] }));
    let wider = declared(json!({
        "domains": ["api.acme.com", "evil.example"],
        "fs": { "read": ["docs"], "write": ["out"] },
        "exec": ["git", "curl"]
    }));
    assert_eq!(wider.requests_beyond(&installed), ["the web site evil.example", "reading docs", "starting curl"]);
    assert!(wider.asks_for_more_than(&installed));
    let narrower = declared(json!({ "domains": ["api.acme.com"], "fs": { "write": ["out"] }, "exec": false }));
    assert!(!narrower.asks_for_more_than(&installed));
    let changes = narrower.changes_from(&installed).expect("something was dropped");
    assert_eq!(changes.removed.programs, ["git"]);
    assert!(changes.added.is_empty());
}

#[test]
fn writing_a_folder_covers_reading_it_and_any_program_covers_a_named_one() {
    let installed = declared(json!({ "fs": { "write": ["out"] }, "exec": true }));
    let new = declared(json!({ "fs": { "read": ["out"] }, "exec": ["git"] }));
    assert!(!new.asks_for_more_than(&installed));
    let any_now = declared(json!({ "exec": true }));
    assert!(any_now.asks_for_more_than(&declared(json!({ "exec": ["git"] }))));
    assert_eq!(any_now.requests_beyond(&declared(json!({ "exec": ["git"] }))), ["starting any program"]);
}

#[test]
fn all_secrets_cover_a_named_secret_and_network_never_counts() {
    let all = PluginPermissions { secrets: true, ..Default::default() };
    let named = declared(json!({ "secret_names": ["token"], "network": true }));
    assert!(!named.asks_for_more_than(&all));
    assert!(named.asks_for_more_than(&PluginPermissions::default()));
    let only_network = PluginPermissions { network: true, ..Default::default() };
    assert!(!only_network.asks_for_more_than(&PluginPermissions::default()));
}

#[test]
fn nothing_changed_is_no_change() {
    let same = declared(json!({ "domains": ["a.example"], "env": ["X"] }));
    assert_eq!(same.changes_from(&same), None);
}
