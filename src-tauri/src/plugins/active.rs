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
    #[cfg(test)]
    test_isolation::record(test_isolation::SNAPSHOT, snapshot.is_some());
    match ACTIVE_SNAPSHOT.write() {
        Ok(mut slot) => *slot = snapshot,
        Err(poisoned) => *poisoned.into_inner() = snapshot,
    }
}

/// The published snapshot, if the app published one.
pub(crate) fn current() -> Option<Arc<PluginSnapshot>> {
    #[cfg(test)]
    if !test_isolation::visible(test_isolation::SNAPSHOT) {
        return None;
    }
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

/// The steps of `flow_yaml` whose plugin is installed and loaded, at a version without their kind
/// (it was updated to a version that dropped them), per plugin in name order. A plugin that is not
/// installed, turned off or failed to load is not listed: that is `AppError::MissingPlugins`.
pub(crate) fn gone_steps(flow_yaml: &str) -> Vec<crate::error::GoneSteps> {
    let (Ok(workflow), Some(snapshot)) = (graphrt_core::Workflow::parse(flow_yaml), current()) else {
        return Vec::new();
    };
    let registry = crate::flow::node_registry();
    let mut gone: Vec<(String, crate::error::GoneSteps)> = Vec::new();
    for node in workflow.graph.nodes.iter().filter(|node| !registry.contains(&node.kind)) {
        let Some((plugin, step)) = node.kind.split_once('.') else { continue };
        let Some(installed) = snapshot
            .plugins
            .iter()
            .find(|state| state.name == plugin && state.load_error.is_none() && !state.turned_off)
        else {
            continue;
        };
        let title = node.title.clone().filter(|title| !title.trim().is_empty()).unwrap_or_else(|| step.to_owned());
        match gone.iter_mut().find(|(name, _)| name == plugin) {
            Some((_, entry)) if !entry.steps.contains(&title) => entry.steps.push(title),
            Some(_) => {}
            None => gone.push((
                plugin.to_owned(),
                crate::error::GoneSteps {
                    plugin: super::display_name::humanize_plugin_name(plugin),
                    version: installed.version.clone(),
                    steps: vec![title],
                },
            )),
        }
    }
    gone.sort_by(|left, right| left.0.cmp(&right.0));
    gone.into_iter().map(|(_, entry)| entry).collect()
}

/// Replaces the published catalog (`None` clears it).
///
/// On Graphrt Studio the published catalog leaves out the plugins that only run in the desktop app
/// (see `desktop_only`), so the builder, the step palette and the plugin search never offer one.
pub(crate) fn publish_catalog(catalog: Option<Arc<CatalogIndex>>) {
    let catalog = catalog.map(super::desktop_only::for_this_host);
    #[cfg(test)]
    test_isolation::record(test_isolation::CATALOG, catalog.is_some());
    match ACTIVE_CATALOG.write() {
        Ok(mut slot) => *slot = catalog,
        Err(poisoned) => *poisoned.into_inner() = catalog,
    }
}

/// Makes `service` the one the builder searches plugins with.
pub(crate) fn publish_search(service: Option<Arc<super::PluginService>>) {
    #[cfg(test)]
    test_isolation::record(test_isolation::SEARCH, service.is_some());
    match ACTIVE_SEARCH.write() {
        Ok(mut slot) => *slot = service,
        Err(poisoned) => *poisoned.into_inner() = service,
    }
}

/// The service the builder searches plugins with, if the app published one.
pub(crate) fn current_search() -> Option<Arc<super::PluginService>> {
    #[cfg(test)]
    if !test_isolation::visible(test_isolation::SEARCH) {
        return None;
    }
    match ACTIVE_SEARCH.read() {
        Ok(slot) => slot.clone(),
        Err(poisoned) => poisoned.into_inner().clone(),
    }
}

/// The published catalog, if the app has one (fetched or saved).
/// Whether the catalog says the plugin `name` reaches nothing outside the computer: no network, no secrets, no hosts and no
/// program it may start. `None` when the catalog is not loaded or does not list it. A step of such a plugin that does not
/// change anything (see [`super::operations::sends`]) can be run in a trial without a credential and without being seen.
pub(crate) fn plugin_reaches_nothing_outside(name: &str) -> Option<bool> {
    let catalog = current_catalog()?;
    let entry = catalog.plugins.iter().find(|entry| entry.name == name)?;
    let permissions = &entry.permissions;
    let starts_programs = match &permissions.exec {
        Some(super::models::CatalogPrograms::Any(any)) => *any,
        Some(super::models::CatalogPrograms::Named(names)) => !names.is_empty(),
        None => false,
    };
    Some(!permissions.network && !permissions.secrets && permissions.domains.is_empty() && !starts_programs)
}

pub(crate) fn current_catalog() -> Option<Arc<CatalogIndex>> {
    #[cfg(test)]
    if !test_isolation::visible(test_isolation::CATALOG) {
        return None;
    }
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

/// Tests only: what one test publishes here is not seen by another test running at the same time.
///
/// The builder decides from the published catalog whether to ask before building and whether a step written by hand
/// stands in for a plugin, so a test that read the catalog another test had just published drew more model calls
/// than its script holds. Tests that publish hold `plugins::tests::ACTIVE_SNAPSHOT_LOCK`, but most builder tests
/// publish nothing and never took it. Each slot remembers the test thread that published it (libtest names a test's
/// thread after the test), and another test's thread reads nothing. The threads of a runtime (`tokio-runtime-worker`)
/// and `main` (one test at a time) see every slot, as before.
#[cfg(test)]
mod test_isolation {
    use std::sync::Mutex;

    pub(super) const SNAPSHOT: usize = 0;
    pub(super) const CATALOG: usize = 1;
    pub(super) const SEARCH: usize = 2;

    static PUBLISHERS: Mutex<[Option<String>; 3]> = Mutex::new([None, None, None]);

    /// The name of this thread when it is a test's own thread.
    fn test_thread() -> Option<String> {
        let current = std::thread::current();
        let name = current.name()?;
        (name != "main" && !name.starts_with("tokio-")).then(|| name.to_owned())
    }

    pub(super) fn record(slot: usize, published: bool) {
        let mut publishers = match PUBLISHERS.lock() {
            Ok(publishers) => publishers,
            Err(poisoned) => poisoned.into_inner(),
        };
        publishers[slot] = if published { test_thread() } else { None };
    }

    pub(super) fn visible(slot: usize) -> bool {
        let publishers = match PUBLISHERS.lock() {
            Ok(publishers) => publishers,
            Err(poisoned) => poisoned.into_inner(),
        };
        match (&publishers[slot], test_thread()) {
            (Some(publisher), Some(reader)) => *publisher == reader,
            _ => true,
        }
    }
}
