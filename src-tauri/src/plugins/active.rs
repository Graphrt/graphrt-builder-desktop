//! The process-wide plugin snapshot every run, compile and builder prompt uses.
//!
//! `flow::node_registry()` and the tool registry of every run are built in many
//! places that have no access to `AppState`, so the app's [`super::PluginService`]
//! publishes its current snapshot here (on start-up and after every install,
//! update, removal, trust or setting change). Readers take an `Arc` clone, so
//! a run keeps the plugins it compiled with even if they change meanwhile.

use std::sync::{Arc, RwLock};

use graphrt_core::tool::ToolRegistry;

use super::host::{PluginSnapshot, SharedSnapshot};
use super::models::CatalogIndex;

static ACTIVE_SNAPSHOT: RwLock<Option<SharedSnapshot>> = RwLock::new(None);
/// The last catalog the app's service fetched or read from its saved copy:
/// the builder prompt lists its plugins and drafts may use their node kinds.
/// The service the builder asks which plugins fit a job (see `plugin_prompt`).
static ACTIVE_SEARCH: RwLock<Option<Arc<super::PluginService>>> = RwLock::new(None);
static ACTIVE_CATALOG: RwLock<Option<Arc<CatalogIndex>>> = RwLock::new(None);

/// Replaces the published snapshot (`None` clears it).
pub(crate) fn publish(snapshot: Option<SharedSnapshot>) {
    match ACTIVE_SNAPSHOT.write() {
        Ok(mut slot) => *slot = snapshot,
        Err(poisoned) => *poisoned.into_inner() = snapshot,
    }
}

/// The published snapshot, if the app published one.
pub(crate) fn current() -> Option<Arc<PluginSnapshot>> {
    match ACTIVE_SNAPSHOT.read() {
        Ok(slot) => slot.clone(),
        Err(poisoned) => poisoned.into_inner().clone(),
    }
}

/// Adds the installed plugins' node kinds to `registry` (called by `flow::node_registry`).
pub fn register_plugin_nodes(registry: &mut graphrt_core::Registry) {
    if let Some(snapshot) = current() {
        snapshot.register_nodes(registry);
    }
}

/// Adds the installed plugins' tool providers to a run's tool registry
/// (next to the `agents` provider).
pub fn add_plugin_tools(tools: &mut ToolRegistry) {
    if let Some(snapshot) = current() {
        snapshot.add_tools(tools);
    }
}

/// Replaces the published catalog (`None` clears it).
///
/// On Graphrt Studio the published catalog leaves out the plugins that only run in the desktop app
/// (see `desktop_only`), so the builder, the step palette and the plugin search never offer one.
pub(crate) fn publish_catalog(catalog: Option<Arc<CatalogIndex>>) {
    let catalog = catalog.map(super::desktop_only::for_this_host);
    match ACTIVE_CATALOG.write() {
        Ok(mut slot) => *slot = catalog,
        Err(poisoned) => *poisoned.into_inner() = catalog,
    }
}

/// Makes `service` the one the builder searches plugins with.
pub(crate) fn publish_search(service: Option<Arc<super::PluginService>>) {
    match ACTIVE_SEARCH.write() {
        Ok(mut slot) => *slot = service,
        Err(poisoned) => *poisoned.into_inner() = service,
    }
}

/// The service the builder searches plugins with, if the app published one.
pub(crate) fn current_search() -> Option<Arc<super::PluginService>> {
    match ACTIVE_SEARCH.read() {
        Ok(slot) => slot.clone(),
        Err(poisoned) => poisoned.into_inner().clone(),
    }
}

/// The published catalog, if the app has one (fetched or saved).
pub(crate) fn current_catalog() -> Option<Arc<CatalogIndex>> {
    match ACTIVE_CATALOG.read() {
        Ok(slot) => slot.clone(),
        Err(poisoned) => poisoned.into_inner().clone(),
    }
}

/// Adds placeholder node kinds for catalog plugins that are not installed to
/// `registry` (called by `flow::draft_node_registry`; never used to run).
pub fn register_catalog_placeholders(registry: &mut graphrt_core::Registry) {
    if let Some(catalog) = current_catalog() {
        super::placeholder::register_placeholders(registry, &catalog);
    }
}
