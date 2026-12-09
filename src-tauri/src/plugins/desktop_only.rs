//! Plugins that only run in the desktop app.
//!
//! Graphrt Studio runs agents on a server, so a plugin that needs the person's own computer
//! (its files and folders, the microphone, a browser or phone session linked to it, a model
//! server on it) cannot work there. graphrt-plugins lists them in `plugin-hosts.json` and the
//! catalog carries `desktop_only: true` and `desktop_only_reason` on their entries. The mark
//! lives in the catalog, not in `graphrt-plugin.json`, because graphrt reads a manifest
//! strictly and an unknown key would make every older app refuse the plugin.
//!
//! - The Plugins screen gets the reason on every host ([`reason_of`]). The Studio screen marks
//!   the plugin and offers no install; the desktop app ignores it.
//! - On Studio the catalog the builder, the step palette and the plugin search read leaves such
//!   a plugin out ([`for_host`], applied where the catalog is published to them).
//! - On Studio an install of one is refused by [`refuse_on_studio`], whatever asked for it.

use std::sync::Arc;

use super::models::{CatalogIndex, CatalogPlugin};
use crate::error::{AppError, AppResult};

/// Said when the catalog marks a plugin but gives no reason (or a blank one).
const FALLBACK_REASON: &str = "It needs your own computer, so it only works in the Graphrt desktop app.";

/// Whether this build is Graphrt Studio (the backend without the desktop app).
pub(crate) const fn serving_studio() -> bool {
    cfg!(all(feature = "studio", not(feature = "desktop")))
}

/// Whether `plugin` only runs in the desktop app: the catalog says so, or it works through an
/// account session linked on the person's own computer (`session.rs`: WhatsApp Web by QR code).
/// The second part covers a version released before the catalog carried the mark.
pub(crate) fn is_desktop_only(plugin: &CatalogPlugin) -> bool {
    plugin.desktop_only || super::session::needs_session(&plugin.name)
}

/// The sentence for a plugin that only runs in the desktop app, `None` for one that runs everywhere.
pub(crate) fn reason_of(plugin: &CatalogPlugin) -> Option<String> {
    if !is_desktop_only(plugin) {
        return None;
    }
    let reason = plugin.desktop_only_reason.as_deref().map(str::trim).filter(|reason| !reason.is_empty());
    Some(reason.unwrap_or(FALLBACK_REASON).to_owned())
}

/// The catalog as the builder reads it on this host: on Studio without the desktop only
/// plugins, so no draft, step or search result ever names one. Elsewhere the same catalog.
pub(crate) fn for_this_host(catalog: Arc<CatalogIndex>) -> Arc<CatalogIndex> {
    for_host(catalog, serving_studio())
}

fn for_host(catalog: Arc<CatalogIndex>, studio: bool) -> Arc<CatalogIndex> {
    if !studio || !catalog.plugins.iter().any(is_desktop_only) {
        return catalog;
    }
    let mut copy = (*catalog).clone();
    copy.plugins.retain(|plugin| !is_desktop_only(plugin));
    Arc::new(copy)
}

/// Refuses the install of a desktop only plugin on Graphrt Studio.
pub(crate) fn refuse_on_studio(plugin: &CatalogPlugin) -> AppResult<()> {
    refuse_for_host(plugin, serving_studio())
}

fn refuse_for_host(plugin: &CatalogPlugin, studio: bool) -> AppResult<()> {
    match reason_of(plugin) {
        Some(reason) if studio => {
            Err(AppError::InvalidInput(format!("{} cannot be added in Graphrt Studio. {reason}", plugin.name)))
        }
        _ => Ok(()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn plugin(extra: serde_json::Value) -> CatalogPlugin {
        let mut entry = serde_json::json!({
            "name": "local-files", "version": "1.0.0", "tarball_url": "https://example.test/x.tgz", "sha256": "a".repeat(64),
        });
        entry.as_object_mut().unwrap().extend(extra.as_object().unwrap().clone());
        serde_json::from_value(entry).unwrap()
    }

    #[test]
    fn only_a_literal_true_marks_a_plugin() {
        for value in
            [serde_json::json!("true"), serde_json::json!(1), serde_json::json!(null), serde_json::json!(false)]
        {
            assert_eq!(reason_of(&plugin(serde_json::json!({ "desktop_only": value }))), None);
        }
        assert_eq!(reason_of(&plugin(serde_json::json!({}))), None);
        assert!(reason_of(&plugin(serde_json::json!({ "desktop_only": true }))).is_some());
    }

    #[test]
    fn the_reason_is_the_catalogs_or_a_plain_fallback() {
        let with_reason =
            plugin(serde_json::json!({ "desktop_only": true, "desktop_only_reason": "  Needs your files.  " }));
        assert_eq!(reason_of(&with_reason).as_deref(), Some("Needs your files."));
        for odd in [serde_json::json!(""), serde_json::json!("   "), serde_json::json!(5)] {
            let marked = plugin(serde_json::json!({ "desktop_only": true, "desktop_only_reason": odd }));
            assert_eq!(reason_of(&marked).as_deref(), Some(FALLBACK_REASON));
        }
    }

    /// `whatsapp-web 0.3.3-experimental.1` was released before the catalog carried the mark. It
    /// is offered again now (a pre-release only plugin), so Studio must still leave it out.
    #[test]
    fn a_plugin_linked_by_a_session_on_this_computer_is_desktop_only_without_the_mark() {
        let linked = plugin(serde_json::json!({ "name": "whatsapp-web" }));
        assert_eq!(reason_of(&linked).as_deref(), Some(FALLBACK_REASON));
        assert!(refuse_for_host(&linked, true).is_err());
        assert!(refuse_for_host(&linked, false).is_ok());
        let index = CatalogIndex {
            plugins: vec![linked, plugin(serde_json::json!({}))],
            schema: 1,
            generated_at: None,
            skills: vec![],
        };
        let on_studio = for_host(Arc::new(index.clone()), true);
        assert_eq!(on_studio.plugins.iter().map(|plugin| plugin.name.as_str()).collect::<Vec<_>>(), ["local-files"]);
        assert_eq!(for_host(Arc::new(index), false).plugins.len(), 2);
    }

    #[test]
    fn an_install_is_refused_on_studio_only() {
        let marked = plugin(serde_json::json!({ "desktop_only": true, "desktop_only_reason": "Needs your files." }));
        let refusal = refuse_for_host(&marked, true).unwrap_err();
        assert!(
            matches!(&refusal, AppError::InvalidInput(message) if message.contains("Graphrt Studio") && message.contains("Needs your files.")),
            "{refusal:?}"
        );
        assert!(refuse_for_host(&marked, false).is_ok());
        assert!(refuse_for_host(&plugin(serde_json::json!({})), true).is_ok());
    }

    #[test]
    fn a_marked_plugin_reaches_the_plugins_screen_with_its_reason() {
        let index = CatalogIndex {
            plugins: vec![
                plugin(serde_json::json!({ "desktop_only": true, "desktop_only_reason": "Needs your files." })),
                {
                    let mut plain = plugin(serde_json::json!({}));
                    plain.name = "open-meteo".into();
                    plain
                },
            ],
            schema: 1,
            generated_at: None,
            skills: vec![],
        };
        let view = super::super::catalog::catalog_view(&index, &[], Default::default(), "9.9.9");
        assert_eq!(view.plugins[0].desktop_only.as_deref(), Some("Needs your files."));
        assert_eq!(view.plugins[1].desktop_only, None);
        assert_eq!(serde_json::to_value(&view.plugins[0]).unwrap()["desktopOnly"], "Needs your files.");
        assert_eq!(serde_json::to_value(&view.plugins[1]).unwrap()["desktopOnly"], serde_json::Value::Null);
    }

    #[test]
    fn studio_reads_a_catalog_without_the_desktop_only_plugins() {
        let mut marked = plugin(serde_json::json!({ "desktop_only": true }));
        marked.name = "local-files".into();
        let mut plain = plugin(serde_json::json!({}));
        plain.name = "open-meteo".into();
        let index =
            Arc::new(CatalogIndex { schema: 1, generated_at: None, plugins: vec![marked, plain], skills: vec![] });
        let names =
            |catalog: &CatalogIndex| catalog.plugins.iter().map(|plugin| plugin.name.clone()).collect::<Vec<_>>();
        assert_eq!(names(&for_host(index.clone(), true)), ["open-meteo"]);
        assert_eq!(names(&for_host(index.clone(), false)), ["local-files", "open-meteo"]);
        assert_eq!(names(&index), ["local-files", "open-meteo"], "the published copy is untouched");
        let unmarked = Arc::new(CatalogIndex { plugins: vec![plugin(serde_json::json!({}))], ..(*index).clone() });
        assert!(Arc::ptr_eq(&for_host(unmarked.clone(), true), &unmarked), "nothing to leave out, nothing copied");
    }

    #[test]
    fn the_builder_offers_no_desktop_only_step_on_studio() {
        let mut catalog = crate::plugins::tests::not_installed_catalog();
        catalog
            .plugins
            .iter_mut()
            .filter(|plugin| plugin.name == "fixture-browser")
            .for_each(|plugin| plugin.desktop_only = true);
        let offered = |catalog: &CatalogIndex, plugin: &str| {
            super::super::operations::operations_of(&[], Some(catalog))
                .iter()
                .filter(|operation| operation.plugin == plugin)
                .count()
        };
        let catalog = Arc::new(catalog);
        assert!(offered(&for_host(catalog.clone(), false), "fixture-browser") > 0, "the desktop app still offers it");
        assert_eq!(offered(&for_host(catalog.clone(), true), "fixture-browser"), 0, "Studio does not");
        assert!(offered(&for_host(catalog, true), "fixture-mail") > 0, "other plugins stay");
    }
}
