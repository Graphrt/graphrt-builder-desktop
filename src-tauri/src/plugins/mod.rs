//! graphrt plugins: install from the graphrt-plugins catalog, trust, settings,
//! and making their node kinds and tools available to every run.
//!
//! - Plugins live in `<app data>/plugins/<name>/`, one folder per plugin, as
//!   published in the catalog's tarballs (`graphrt-plugin.json` + files pinned
//!   by `checksums`).
//! - [`PluginService`] (in `AppState`) owns a graphrt `PluginHost` built from
//!   that folder, rebuilt whenever plugins, trust or settings change, and
//!   publishes it process-wide (see [`active`]) so `flow::node_registry()`
//!   compiles plugin kinds and every run's tool registry gets plugin tools.
//! - Trusting a plugin is an explicit user action. Only trusted plugins get
//!   plaintext secrets (graphrt `PluginHost::trust`) and the settings they
//!   request (`permissions.env`), which are kept in the keychain
//!   (`CredentialStore::set_plugin_config`) and passed to the plugin process
//!   with the plugin runtime's (Node) environment (see `host.rs`).
//! - Installing downloads over HTTPS (size-capped), checks the catalog's
//!   sha256, extracts safely into a staging folder, loads the plugin with
//!   graphrt (manifest + entrypoint checksums), then moves it into place.
//! - The catalog is read from `index-v2.json` (slim index + per-version detail
//!   files, see [`details`]) with v1 `index.json` as the fallback; see
//!   `catalog_fetch.rs`.

mod action;
pub mod active;
pub(crate) mod app_requirement;
pub(crate) mod archive;
pub mod auto_update;
mod catalog;
mod catalog_fetch;
mod catalog_signature;
mod desktop_only;
mod details;
pub(crate) mod display_name;
pub mod download;
pub mod environments;
pub mod events;
pub(crate) mod host;
mod icons;
mod install;
pub mod isolated;
mod job_match;
pub(crate) mod malware_yank;
pub(crate) mod marketplace;
pub mod models;
pub(crate) mod operations;
mod optional_settings;
mod placeholder;
mod platforms;
pub(crate) mod plugin_prompt;
pub(crate) mod plugin_search;
pub(crate) mod project_link;
pub(crate) use project_link::check_before_run as check_project_plugins_before_run;
mod prompt_guide;
pub(crate) mod ready_agents;
pub mod requirements;
pub(crate) mod risk;
pub(crate) mod run_env;
mod sending;
pub(crate) mod session;
mod setting_spec;
mod setting_value;
mod settings;
mod sideload;
mod skill_catalog;
pub(crate) mod source;
pub mod tool_approvals;

#[cfg(test)]
pub(crate) mod tests;

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex, OnceLock, RwLock};
use std::time::Duration;

pub use active::{add_plugin_tools, register_catalog_placeholders, register_plugin_nodes};
pub use catalog::DEFAULT_CATALOG_URL;
pub(crate) use catalog::{is_newer_version, runs_on_this_graphrt, version_is_at_least};
use display_name::resolve_display_name;
use download::{require_https, Downloader, ProgressCallback};
use events::PluginEventSink;
use host::{build_snapshot, HostInputs, PluginSnapshot, PluginState, SharedSnapshot};
pub use marketplace::DEFAULT_MARKETPLACE_URL;
use models::{
    InstallRecord, InstalledPlugin, McpServerSummary, MissingPlugin, PluginActionResult, PluginEvent,
    PluginInstallStage, PluginPermissions, PluginTemplateInfo, SettingDeclaration,
};
pub(crate) use placeholder::{catalog_config_problems, catalog_config_schema, catalog_contract, catalog_output_names};
pub use prompt_guide::installed_plugins_guide;
pub(crate) use prompt_guide::{asks_for_data_checks, plugins_aliased_by};
pub use sending::{is_sending_operation, is_sending_plugin_kind};

use crate::credentials::CredentialStore;
use crate::error::{AppError, AppResult};
use crate::node_runtime::{BrowserRuntimeStatus, NodeRuntime, PluginRuntimeStatus};
use crate::storage::Database;

/// Folder under the app data folder holding one folder per plugin.
pub const PLUGINS_DIR_NAME: &str = "plugins";
/// Folder under the app data folder for plugin state (browser profiles).
pub const PLUGIN_DATA_DIR_NAME: &str = "plugin-data";
/// The saved v1 catalog, next to the plugins folder.
const CATALOG_CACHE_FILE_NAME: &str = "plugin-catalog.json";
/// The saved v2 catalog (`index-v2.json`), next to the v1 copy.
const CATALOG_V2_CACHE_FILE_NAME: &str = "plugin-catalog-v2.json";
/// Written once a v2 index was fetched: v1 is never used again (see `catalog_fetch.rs`).
const CATALOG_V2_MARKER_FILE_NAME: &str = "plugin-catalog-v2.seen";
/// The newest `generated_at` accepted per catalog index (rollback protection).
const CATALOG_NEWEST_SEEN_FILE_NAME: &str = "plugin-catalog-newest.json";
/// Largest plugin tarball accepted.
const MAX_TARBALL_BYTES: u64 = 256 * 1024 * 1024;
const CATALOG_TIMEOUT: Duration = Duration::from_secs(20);
/// How long building an agent waits for the catalog before using the saved copy.
const BUILDER_CATALOG_TIMEOUT: Duration = Duration::from_secs(5);
const TARBALL_TIMEOUT: Duration = Duration::from_secs(10 * 60);
/// Download progress is reported at most every this many bytes.
const PROGRESS_STEP_BYTES: u64 = 256 * 1024;

/// How an install reports progress and which permissions it may bring in.
#[derive(Debug, Clone)]
struct InstallMode {
    /// `None`: any (an update the user started; trust drops when it asks for more).
    /// `Some`: a plugin asking for more than this is refused and nothing changes.
    permission_limit: Option<install::PermissionLimit>,
    /// Sends `install_progress` events (off for background updates).
    reports_progress: bool,
    /// A version the marketplace pins (an earlier or a beta one) instead of the catalog's current.
    version: Option<String>,
}

impl InstallMode {
    /// The user approved `permissions` on screen (install card, builder requirement card):
    /// a manifest asking for more is refused.
    fn approved(permissions: PluginPermissions) -> Self {
        let origin = install::PermissionLimitOrigin::UserApproval;
        Self {
            permission_limit: Some(install::PermissionLimit { permissions, origin }),
            reports_progress: true,
            version: None,
        }
    }

    /// An update the user did not approve one by one: no new permissions, no progress.
    fn within(permissions: PluginPermissions) -> Self {
        let origin = install::PermissionLimitOrigin::InstalledVersion;
        Self {
            permission_limit: Some(install::PermissionLimit { permissions, origin }),
            reports_progress: false,
            version: None,
        }
    }

    /// [`InstallMode::approved`] for one marketplace version.
    fn approved_version(permissions: PluginPermissions, version: &str) -> Self {
        Self { version: Some(version.to_owned()), ..Self::approved(permissions) }
    }

    /// Downloads and checks one marketplace version, then refuses it with what it asks for:
    /// never installs anything (the first press on the Versions list).
    fn look_at_version(version: &str) -> Self {
        let origin = install::PermissionLimitOrigin::OnlyLook;
        Self {
            permission_limit: Some(install::PermissionLimit { permissions: PluginPermissions::default(), origin }),
            reports_progress: true,
            version: Some(version.to_owned()),
        }
    }
}

/// What [`PluginService::new`] needs.
#[derive(Debug)]
pub struct PluginServiceConfig {
    /// The app data folder; plugins go to `<app_data_dir>/plugins`.
    pub app_data_dir: PathBuf,
    pub catalog_url: String,
    pub db: Arc<Database>,
    pub credentials: Arc<CredentialStore>,
    pub node_runtime: Arc<NodeRuntime>,
    pub downloader: Arc<dyn Downloader>,
    pub events: Arc<dyn PluginEventSink>,
}

/// Installed plugins, their trust and settings, and the graphrt host built from them.
pub struct PluginService {
    plugins_dir: PathBuf,
    plugin_data_dir: PathBuf,
    /// `<app data>/runtimes`: Python environments of plugins (see `environments`).
    runtimes_dir: PathBuf,
    /// Where browser plugins write live view frames (`crate::live_view`).
    live_view_dir: PathBuf,
    /// The saved v1 and v2 catalogs.
    catalog_files: catalog::SavedCatalogFiles,
    /// Downloaded plugin icons (see [`icons`]), next to the catalog cache.
    icons_dir: PathBuf,
    /// The v1 `index.json` URL (the fallback).
    catalog_url: String,
    /// The `index-v2.json` URL next to it, tried first.
    catalog_v2_url: Option<String>,
    /// Catalog v2 plugin details, saved under `plugin-details/`.
    details: Arc<details::DetailStore>,
    db: Arc<Database>,
    credentials: Arc<CredentialStore>,
    node_runtime: Arc<NodeRuntime>,
    downloader: Arc<dyn Downloader>,
    events: Arc<dyn PluginEventSink>,
    snapshot: RwLock<SharedSnapshot>,
    /// The catalog fetched this session and when (shared with the detail sync).
    catalog: catalog_fetch::CatalogSlot,
    /// The known catalog computed last (see `catalog_fetch::KnownCatalogMemo`).
    known_catalog_memo: catalog_fetch::KnownCatalogMemo,
    /// The background detail sync of the last catalog fetch, if one runs.
    detail_sync: Mutex<Option<tokio::task::JoinHandle<()>>>,
    /// `name -> icon_url` of the saved catalog, read once when no catalog was fetched yet.
    saved_catalog_icon_urls: OnceLock<HashMap<String, Option<String>>>,
    /// Icon URLs that failed to download this session, so lists do not retry them per card.
    failed_icon_urls: Mutex<HashSet<String>>,
    /// Serializes installs, updates, removals and trust / setting changes.
    changes: tokio::sync::Mutex<()>,
    /// The app's service publishes its snapshot process-wide; test services do not.
    publishes_globally: Arc<AtomicBool>,
    /// This app's version, compared with a catalog entry's `min_app_version`
    /// (see [`app_requirement`]); tests set another one.
    app_version: String,
    /// The plugin marketplace read before the static index (see [`marketplace`]); `None`
    /// reads only the static index.
    marketplace: Option<marketplace::MarketplaceSource>,
    /// The last verified marketplace head (fetched or saved): yanks, deprecations, versions.
    marketplace_head: Mutex<Option<graphrt_plugin::marketplace::VerifiedHead>>,
    /// Woken when a head was remembered, so a yank in it is applied at once (see `malware_yank`).
    head_changed: tokio::sync::Notify,
    /// Download counts per plugin from the marketplace (`/v1/stats`, unsigned display data).
    marketplace_downloads: Mutex<std::collections::HashMap<String, marketplace::DownloadCounts>>,
    /// The marketplace plugin search: cache, breaker and switch (see [`plugin_search`]).
    plugin_search: plugin_search::SearchState,
}

impl std::fmt::Debug for PluginService {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("PluginService")
            .field("plugins_dir", &self.plugins_dir)
            .field("snapshot", &*self.snapshot())
            .finish_non_exhaustive()
    }
}

impl PluginService {
    /// Creates the service and loads the installed plugins (load errors are
    /// reported per plugin, never fatal). Catalogs must be signed with a built-in key
    /// (see [`catalog_signature`]).
    pub fn new(config: PluginServiceConfig) -> Self {
        Self::with_catalog_keys(config, catalog_signature::CatalogKeys::built_in())
    }

    /// Reads the catalog from the plugin marketplace at `base_url` first (the static index
    /// stays the fallback), and allows its `/blobs/` for icons and detail files.
    pub(crate) fn with_marketplace(mut self, base_url: &str) -> Self {
        let app_data_dir = self.catalog_files.v2.parent().map(Path::to_path_buf).unwrap_or_default();
        let source = marketplace::MarketplaceSource::new(base_url, &app_data_dir);
        self.catalog_files.asset_prefixes.push(source.blob_prefix());
        self.marketplace = Some(source);
        self
    }

    /// The same service as an app of `app_version` would run it.
    #[cfg(test)]
    pub(crate) fn with_app_version(mut self, app_version: &str) -> Self {
        app_version.clone_into(&mut self.app_version);
        self
    }

    /// [`PluginService::new`] trusting catalogs signed with `catalog_keys` (tests sign
    /// their fixture catalogs with a throwaway key; the app always uses the built-in keys).
    fn with_catalog_keys(config: PluginServiceConfig, catalog_keys: catalog_signature::CatalogKeys) -> Self {
        let plugins_dir = config.app_data_dir.join(PLUGINS_DIR_NAME);
        install::clean_leftovers(&plugins_dir);
        let service = Self {
            catalog_files: catalog::SavedCatalogFiles {
                v1: config.app_data_dir.join(CATALOG_CACHE_FILE_NAME),
                v2: config.app_data_dir.join(CATALOG_V2_CACHE_FILE_NAME),
                v2_marker: config.app_data_dir.join(CATALOG_V2_MARKER_FILE_NAME),
                newest_seen: config.app_data_dir.join(CATALOG_NEWEST_SEEN_FILE_NAME),
                asset_prefixes: catalog::release_asset_prefix(&config.catalog_url).into_iter().collect(),
                keys: catalog_keys,
            },
            details: Arc::new(details::DetailStore::new(
                config.app_data_dir.join(details::DETAILS_DIR_NAME),
                config.downloader.clone(),
            )),
            catalog_v2_url: catalog::v2_catalog_url(&config.catalog_url),
            icons_dir: config.app_data_dir.join(icons::ICONS_DIR_NAME),
            plugin_data_dir: config.app_data_dir.join(PLUGIN_DATA_DIR_NAME),
            runtimes_dir: config.app_data_dir.join(environments::RUNTIMES_DIR_NAME),
            live_view_dir: config.app_data_dir.join(crate::live_view::LIVE_VIEW_DIR_NAME),
            plugins_dir,
            catalog_url: config.catalog_url,
            db: config.db,
            credentials: config.credentials,
            node_runtime: config.node_runtime,
            downloader: config.downloader,
            events: config.events,
            snapshot: RwLock::new(Arc::new(PluginSnapshot::empty())),
            catalog: Arc::new(Mutex::new(None)),
            known_catalog_memo: catalog_fetch::KnownCatalogMemo::default(),
            detail_sync: Mutex::new(None),
            saved_catalog_icon_urls: OnceLock::new(),
            failed_icon_urls: Mutex::new(HashSet::new()),
            changes: tokio::sync::Mutex::new(()),
            publishes_globally: Arc::new(AtomicBool::new(false)),
            app_version: app_requirement::APP_VERSION.to_owned(),
            marketplace: None,
            marketplace_head: Mutex::new(None),
            head_changed: tokio::sync::Notify::new(),
            marketplace_downloads: Mutex::new(std::collections::HashMap::new()),
            plugin_search: plugin_search::SearchState::new(&config.app_data_dir),
        };
        service.catalog_files.remove_obsolete_v1();
        service.reload();
        service
    }

    /// Makes this service's plugins the ones every run and compile uses, and publishes
    /// the known catalog for drafts.
    pub fn activate(&self) {
        self.activate_installed();
        self.publish_known_catalog();
    }

    /// Lets the builder ask this service which plugins fit a job (the marketplace search).
    pub fn publish_search(self: &Arc<Self>) {
        active::publish_search(Some(self.clone()));
    }

    /// The cheap half of [`PluginService::activate`]: the installed plugins (what runs
    /// need) become the process-wide ones. The app publishes the catalog (a disk read and
    /// signature check) later with [`PluginService::publish_known_catalog`].
    pub fn activate_installed(&self) {
        self.publishes_globally.store(true, Ordering::SeqCst);
        active::publish(Some(self.snapshot()));
    }

    /// The Node runtime plugin processes run on.
    pub fn node_runtime(&self) -> &Arc<NodeRuntime> {
        &self.node_runtime
    }

    pub(crate) fn snapshot(&self) -> SharedSnapshot {
        match self.snapshot.read() {
            Ok(snapshot) => snapshot.clone(),
            Err(poisoned) => poisoned.into_inner().clone(),
        }
    }

    /// The built-in node kinds plus this service's plugin kinds.
    pub fn node_registry(&self) -> graphrt_core::Registry {
        let mut registry = crate::flow::builtin_node_registry();
        self.snapshot().register_nodes(&mut registry);
        registry
    }

    /// [`PluginService::node_registry`] plus placeholders for the node kinds of
    /// catalog plugins that are not installed: validates drafts, never runs.
    pub fn draft_node_registry(&self) -> graphrt_core::Registry {
        let mut registry = self.node_registry();
        self.add_catalog_placeholders(&mut registry);
        registry
    }

    /// Adds placeholders for the node kinds of known catalog plugins that `registry` does not
    /// have yet: validates, never runs.
    pub(crate) fn add_catalog_placeholders(&self, registry: &mut graphrt_core::Registry) {
        if let Some(catalog) = self.known_catalog() {
            placeholder::register_placeholders(registry, &catalog);
        }
    }

    /// The name people see of the plugin `name` of the catalog the app knows (fetched or
    /// saved), and whether it loads on this app's graphrt ([`runs_on_this_graphrt`]); `None`
    /// when the catalog has no such plugin.
    pub(crate) fn catalog_display_name(&self, name: &str) -> Option<(String, bool)> {
        let catalog = self.known_catalog()?;
        let entry = catalog.plugins.iter().find(|entry| entry.name == name)?;
        Some((display_name::resolve_display_name(name, [entry.display_name.as_deref()]), runs_on_this_graphrt(entry)))
    }

    /// The builder prompt section for this service's plugins (installed ones, then
    /// catalog plugins not installed yet: with their steps when `job` names them).
    pub fn prompt_guide(&self, job: &str) -> String {
        let plugins = &self.snapshot().plugins;
        let catalog = self.known_catalog();
        let hits = plugin_search::local_hits(job, plugins, catalog.as_deref(), prompt_guide::MAX_LISTED_PLUGINS);
        let outcome = plugin_search::SearchOutcome { hits, source: plugin_search::SearchSource::Local };
        prompt_guide::plugin_guide(plugins, catalog.as_deref(), job, &outcome, &[])
    }

    /// What `flow_yaml` needs from plugins (see [`requirements`]).
    ///
    /// # Errors
    /// `Database` / `Credentials` when install records or the keychain cannot be read.
    pub fn requirements(&self, flow_yaml: &str) -> AppResult<Vec<requirements::PluginRequirement>> {
        self.requirements_with(flow_yaml, &run_env::PluginEnv::new())
    }

    /// [`Self::requirements`] of a workflow whose runs get `run_values` (an imported project's
    /// `plugin_env`): a setting given there counts as set.
    ///
    /// # Errors
    /// As [`Self::requirements`].
    pub fn requirements_with(
        &self,
        flow_yaml: &str,
        run_values: &run_env::PluginEnv,
    ) -> AppResult<Vec<requirements::PluginRequirement>> {
        let snapshot = self.snapshot();
        let records = settings::install_records(&self.db)?;
        let catalog = self.known_catalog();
        let browser_ready = |plugin: &str| self.browser_ready_for(plugin);
        let node_runtime_ready = self.node_runtime.node_runtime_status() == BrowserRuntimeStatus::Installed;
        let session_linked = |plugin: &str| session::needs_session(plugin).then(|| self.session_linked(plugin));
        let sources = requirements::RequirementSources {
            installed: &snapshot.plugins,
            install_records: &records,
            catalog: catalog.as_deref(),
            credentials: &self.credentials,
            browser_ready: &browser_ready,
            node_runtime_ready,
            session_linked: &session_linked,
            run_values,
        };
        requirements::plugin_requirements(flow_yaml, &sources)
    }

    /// Whether `plugin`'s account session is known to be linked; an unreadable setting counts as not linked.
    fn session_linked(&self, plugin: &str) -> bool {
        session::is_linked(&self.db, plugin).unwrap_or_else(|error| {
            log::warn!("could not read the session state of plugin {plugin}: {error}");
            false
        })
    }

    /// Whether Chromium is ready for `plugin`: the build its own Playwright
    /// expects when it is installed, any Chromium otherwise.
    fn browser_ready_for(&self, plugin: &str) -> bool {
        let plugin_dir = self.plugins_dir.join(plugin);
        let status = match self.node_runtime.browser_runtime_status_for(&plugin_dir) {
            Ok(status) => status,
            Err(_) => self.node_runtime.browser_runtime_status(),
        };
        status == BrowserRuntimeStatus::Installed
    }

    /// Rebuilds the graphrt host from the plugin folder, trust and settings.
    pub fn reload(&self) {
        let trusted = match settings::trusted_plugins(&self.db) {
            Ok(trusted) => trusted,
            Err(error) => {
                log::warn!("could not read trusted plugins, trusting none: {error}");
                Default::default()
            }
        };
        let base_registry = crate::flow::builtin_node_registry();
        let mut process_env = self.node_runtime.plugin_process_env();
        process_env.push(crate::live_view::plugin_env_entry(&self.live_view_dir));
        // The runtime's install location until it is downloaded: plugins then fail to start
        // with that path, and work as soon as it is installed.
        let node_executable = Some(self.node_runtime.node_command_path());
        let inputs = HostInputs {
            trusted: &trusted,
            credentials: &self.credentials,
            process_env: &process_env,
            base_registry: &base_registry,
            plugin_data_dir: &self.plugin_data_dir,
            node_executable: node_executable.as_deref(),
            environments: Some(environments::offline_provider(&self.runtimes_dir)),
        };
        let snapshot = Arc::new(build_snapshot(&self.plugins_dir, &inputs));
        // A plugin turned off as harmful is told once, by `malware_yank`, not as a load error.
        for plugin in snapshot.plugins.iter().filter(|plugin| !plugin.turned_off) {
            if let Some(message) = &plugin.load_error {
                log::warn!("plugin {} could not be loaded: {message}", plugin.name);
                self.events.send(PluginEvent::LoadError { name: plugin.name.clone(), message: message.clone() });
            }
        }
        match self.snapshot.write() {
            Ok(mut slot) => *slot = snapshot.clone(),
            Err(poisoned) => *poisoned.into_inner() = snapshot.clone(),
        }
        self.sync_mcp_servers(&snapshot);
        if self.publishes_globally.load(Ordering::SeqCst) {
            active::publish(Some(snapshot));
            self.publish_auto_approved();
        }
    }

    /// Publishes the tools the owner lets run without asking (see `tool_approvals`). A read
    /// failure publishes none, so every tool asks.
    fn publish_auto_approved(&self) {
        match tool_approvals::load(&self.db) {
            Ok(choices) => tool_approvals::publish(choices),
            Err(error) => {
                log::warn!("could not read the plugin tools that run without asking, all of them ask: {error}");
                tool_approvals::publish(tool_approvals::AutoApproved::new());
            }
        }
    }

    /// Lets `tool` of plugin `name` run without asking first (`runs_without_asking: true`), in
    /// every agent and run, or makes it ask again.
    ///
    /// # Errors
    /// `NotFound` when the plugin is not installed; `InvalidInput` when it has no tool `tool`
    /// that asks first; `Database` when saving fails.
    pub async fn set_tool_runs_without_asking(
        &self,
        name: &str,
        tool: &str,
        runs_without_asking: bool,
    ) -> AppResult<InstalledPlugin> {
        let _change = self.changes.lock().await;
        self.require_installed(name)?;
        let tool = tool.trim();
        let asks_first = self.snapshot().plugin(name).is_some_and(|plugin| {
            tool_approvals::tool_approvals(&plugin.tool_specs, None).iter().any(|approval| approval.tool == tool)
        });
        // Making a tool ask again is always allowed (an update may have removed it).
        if runs_without_asking && !asks_first {
            return Err(AppError::InvalidInput(format!("plugin {name} has no tool {tool} that asks first")));
        }
        tool_approvals::save(&self.db, name, tool, runs_without_asking)?;
        if self.publishes_globally.load(Ordering::SeqCst) {
            self.publish_auto_approved();
        }
        self.events.send(PluginEvent::PluginsChanged);
        self.installed(name)
    }

    /// Makes Connections > MCP servers match the installed MCP preset plugins.
    fn sync_mcp_servers(&self, snapshot: &PluginSnapshot) {
        let presets: Vec<(String, host::PluginMcpServer)> = snapshot
            .plugins
            .iter()
            .filter(|plugin| plugin.load_error.is_none())
            .filter_map(|plugin| plugin.mcp_server.clone().map(|server| (plugin.name.clone(), server)))
            .collect();
        match crate::mcp::plugin_servers::sync(&self.db, &self.credentials, &presets) {
            Ok((outcome, definitions)) => {
                for (plugin, reason) in &outcome.skipped {
                    log::warn!("plugin {plugin}: its MCP server was not added: {reason}");
                    self.events.send(PluginEvent::LoadError { name: plugin.clone(), message: reason.clone() });
                }
                if self.publishes_globally.load(Ordering::SeqCst) {
                    crate::mcp::publish(definitions);
                }
            }
            Err(error) => log::warn!("could not update the MCP servers of the installed plugins: {error}"),
        }
    }

    /// The templates of the installed plugins, with the plugin's display name: the starter
    /// prompts of their manifests, then the ready-made agents whose workflow passes its check
    /// (see `ready_agents.rs`; one that does not is logged and left out).
    pub fn templates(&self) -> Vec<PluginTemplateInfo> {
        let snapshot = self.snapshot();
        let display_names = self.plugin_display_names();
        let registry = self.node_registry();
        let loaded: HashSet<&str> = snapshot
            .plugins
            .iter()
            .filter(|plugin| plugin.load_error.is_none())
            .map(|plugin| plugin.name.as_str())
            .collect();
        let mut templates = Vec::new();
        for plugin in snapshot.plugins.iter().filter(|plugin| plugin.load_error.is_none()) {
            let display_name = display_names.get(&plugin.name).cloned().unwrap_or_else(|| plugin.name.clone());
            templates.extend(plugin.templates.iter().map(|template| PluginTemplateInfo {
                plugin: plugin.name.clone(),
                plugin_display_name: display_name.clone(),
                id: template.id.clone(),
                title: template.title.clone(),
                description: template.description.clone(),
                prompt: template.prompt.clone(),
                ready_to_use: false,
                language: None,
                missing_plugins: Vec::new(),
            }));
            for agent in &plugin.ready_agents {
                // A ready-made agent never replaces a manifest template with the same id.
                if plugin.templates.iter().any(|template| template.id == agent.id) {
                    continue;
                }
                // Its workflow cannot be compiled before the plugins it uses are loaded, so
                // that agent is offered with what is missing and checked once they are.
                let missing_plugins: Vec<MissingPlugin> = agent
                    .uses_plugins
                    .iter()
                    .filter(|name| !loaded.contains(name.as_str()))
                    .map(|name| MissingPlugin {
                        name: name.clone(),
                        display_name: display_names
                            .get(name)
                            .cloned()
                            .unwrap_or_else(|| resolve_display_name(name, [None])),
                    })
                    .collect();
                if missing_plugins.is_empty() {
                    let checked = ready_agents::check_workflow(
                        &plugin.name,
                        &agent.uses_plugins,
                        &agent.workflow_yaml,
                        &registry,
                    );
                    if let Err(reason) = checked {
                        log::warn!(
                            "not offering the ready-made agent {} of plugin {}: {reason}",
                            agent.id,
                            plugin.name
                        );
                        continue;
                    }
                }
                templates.push(PluginTemplateInfo {
                    plugin: plugin.name.clone(),
                    plugin_display_name: display_name.clone(),
                    id: agent.id.clone(),
                    title: agent.title.clone(),
                    description: agent.description.clone(),
                    prompt: String::new(),
                    ready_to_use: true,
                    language: agent.language.clone(),
                    missing_plugins,
                });
            }
        }
        templates
    }

    /// Makes an agent from the ready-made agent `id` of `plugin`: its title, description and
    /// workflow, as a task agent in the user's list.
    ///
    /// # Errors
    /// As [`PluginService::ready_agent`]; `Database` when the agent cannot be saved.
    pub fn create_ready_agent(&self, plugin: &str, id: &str) -> AppResult<crate::storage::models::Agent> {
        let ready = self.ready_agent(plugin, id)?;
        let agent = self.db.create_agent(crate::storage::models::NewAgent {
            name: ready.title,
            kind: crate::storage::models::AgentKind::Task,
            description: ready.description,
            flow_yaml: ready.workflow_yaml,
        })?;
        log::info!("made agent {} from the ready-made agent {id} of plugin {plugin}", agent.id);
        Ok(agent)
    }

    /// The ready-made agent `id` of the installed plugin `plugin`, checked again right before
    /// it becomes an agent (the plugin may have been updated since the screen listed it).
    ///
    /// # Errors
    /// `NotFound` when the plugin is not loaded or ships no such agent; `InvalidInput` when
    /// its workflow does not pass the check.
    pub(crate) fn ready_agent(&self, plugin: &str, id: &str) -> AppResult<ready_agents::ReadyAgent> {
        let snapshot = self.snapshot();
        let agent = snapshot
            .plugin(plugin)
            .filter(|state| state.load_error.is_none())
            .and_then(|state| state.ready_agents.iter().find(|agent| agent.id == id))
            .ok_or_else(|| AppError::NotFound(format!("the ready-made agent {id} of plugin {plugin}")))?;
        let missing: Vec<&str> = agent
            .uses_plugins
            .iter()
            .map(String::as_str)
            .filter(|name| snapshot.plugin(name).is_none_or(|state| state.load_error.is_some()))
            .collect();
        if !missing.is_empty() {
            return Err(AppError::InvalidInput(format!(
                "the ready-made agent {id} needs these plugins installed first: {}",
                missing.join(", ")
            )));
        }
        ready_agents::check_workflow(plugin, &agent.uses_plugins, &agent.workflow_yaml, &self.node_registry())
            .map_err(|reason| AppError::InvalidInput(format!("the ready-made agent {id} cannot be used: {reason}")))?;
        Ok(agent.clone())
    }

    /// What is declared about `plugin`'s settings: its own `graphrt-settings.json`, then the
    /// known catalog's entry (never for a sideloaded plugin, which is not the catalog's).
    fn setting_declarations(&self, plugin: &PluginState, is_local: bool) -> Vec<SettingDeclaration> {
        let catalog = if is_local { None } else { self.known_catalog() };
        let from_catalog = catalog
            .as_deref()
            .and_then(|catalog| catalog.plugins.iter().find(|entry| entry.name == plugin.name))
            .map(|entry| entry.settings.as_slice())
            .unwrap_or_default();
        setting_spec::merged(&plugin.settings, from_catalog)
    }

    /// The saved value of a setting, for the plugin listing. A keychain that cannot be read
    /// (locked, say) shows the setting as not set instead of failing the whole listing, which
    /// would report an install that worked as failed; saving then says what is wrong.
    fn stored_setting(&self, plugin: &str, variable: &str) -> Option<String> {
        self.credentials.read_plugin_config(plugin, variable).unwrap_or_else(|error| {
            log::warn!("could not read the {variable} setting of plugin {plugin}: {error}");
            None
        })
    }

    /// Every installed plugin with trust, setting status and load errors.
    ///
    /// # Errors
    /// `Database` when the settings table cannot be read.
    pub fn list_installed(&self) -> AppResult<Vec<InstalledPlugin>> {
        let snapshot = self.snapshot();
        let records = settings::install_records(&self.db)?;
        let auto_approved = tool_approvals::load(&self.db)?;
        let session_display_names = self.session_catalog_display_names();
        snapshot
            .plugins
            .iter()
            .map(|plugin| {
                let record = records.get(&plugin.name).cloned().unwrap_or_default();
                let declarations = self.setting_declarations(plugin, record.is_local());
                let config = plugin
                    .permissions
                    .env
                    .iter()
                    .map(|variable| {
                        let stored = self.stored_setting(&plugin.name, variable);
                        setting_spec::profile(variable, &declarations).status(variable, stored)
                    })
                    .collect();
                // A sideloaded plugin never takes a catalog plugin's name, icon or links.
                let session_display_name = if record.is_local() {
                    None
                } else {
                    session_display_names.get(&plugin.name).and_then(Option::as_deref)
                };
                let display_name =
                    resolve_display_name(&plugin.name, [session_display_name, record.display_name.as_deref()]);
                Ok(InstalledPlugin {
                    name: plugin.name.clone(),
                    display_name,
                    version: plugin.version.clone(),
                    description: plugin.description.clone(),
                    permissions: plugin.permissions.clone(),
                    trusted: plugin.trusted,
                    needs_browser: record.needs_browser,
                    needs_node_runtime: plugin.needs_node,
                    nodes: plugin.nodes(),
                    tools: plugin.tools.clone(),
                    tool_approvals: tool_approvals::tool_approvals(&plugin.tool_specs, auto_approved.get(&plugin.name)),
                    config,
                    load_error: plugin.load_error.clone(),
                    turned_off_for_safety: plugin.turned_off,
                    warnings: plugin.warnings.clone(),
                    readme_url: record.readme_url,
                    icon_url: record.icon_url,
                    source: record.source,
                    publisher: record.publisher,
                    repository_url: record.repository_url,
                    local_path: record.local_path,
                    mcp_server: plugin.mcp_server.as_ref().map(|server| McpServerSummary {
                        url: server.spec.url.clone(),
                        auth: auth_name(server.spec.auth).to_owned(),
                    }),
                })
            })
            .collect()
    }

    /// The tools of every loaded plugin as their manifests declare them, by plugin name
    /// (tool provider). Plugins that failed to load have none.
    pub fn tool_specs(&self) -> Vec<(String, Vec<graphrt_core::tool::ToolSpec>)> {
        let snapshot = self.snapshot();
        snapshot
            .plugins
            .iter()
            .filter(|plugin| plugin.is_loaded() && !plugin.tool_specs.is_empty())
            .map(|plugin| (plugin.name.clone(), plugin.tool_specs.clone()))
            .collect()
    }

    /// What people see for each plugin the app knows (installed ones, then the known
    /// catalog), keyed by technical name. Reading the install records may fail; the
    /// installed plugins then fall back to their catalog or humanized names.
    pub fn plugin_display_names(&self) -> HashMap<String, String> {
        let mut names: HashMap<String, String> = self
            .known_catalog()
            .map(|catalog| {
                catalog
                    .plugins
                    .iter()
                    .map(|plugin| {
                        (plugin.name.clone(), resolve_display_name(&plugin.name, [plugin.display_name.as_deref()]))
                    })
                    .collect()
            })
            .unwrap_or_default();
        match self.list_installed() {
            Ok(installed) => names.extend(installed.into_iter().map(|plugin| (plugin.name, plugin.display_name))),
            Err(error) => log::warn!("could not read the installed plugins' names: {error}"),
        }
        names
    }

    /// One installed plugin.
    ///
    /// # Errors
    /// `NotFound` when it is not installed.
    pub fn installed(&self, name: &str) -> AppResult<InstalledPlugin> {
        self.list_installed()?
            .into_iter()
            .find(|plugin| plugin.name == name)
            .ok_or_else(|| AppError::NotFound(format!("plugin {name}")))
    }

    /// The README link of a plugin, from the installed copy or the known catalog
    /// (never fetched for this). Only `https://` links are returned.
    ///
    /// # Errors
    /// `NotFound` when neither lists the plugin or it has no README link;
    /// `InvalidInput` when the link is not `https://`.
    pub fn readme_url(&self, name: &str) -> AppResult<String> {
        self.plugin_link(name, "README", |installed| installed.readme_url.clone(), |entry| entry.readme_url.clone())
    }

    /// The source repository link of a plugin, looked up like [`PluginService::readme_url`].
    ///
    /// # Errors
    /// `NotFound` when neither lists the plugin or it has no repository link;
    /// `InvalidInput` when the link is not `https://`.
    pub fn repository_url(&self, name: &str) -> AppResult<String> {
        self.plugin_link(
            name,
            "repository",
            |installed| installed.repository_url.clone(),
            |entry| entry.repository_url.clone(),
        )
    }

    /// A link of `name` from the installed copy, else the known catalog (never for a
    /// sideloaded plugin: a catalog plugin of the same name is a different plugin).
    fn plugin_link(
        &self,
        name: &str,
        label: &str,
        from_installed: impl Fn(&InstalledPlugin) -> Option<String>,
        from_catalog: impl Fn(&models::CatalogPlugin) -> Option<String>,
    ) -> AppResult<String> {
        let installed = self.installed(name).ok();
        let is_local = installed.as_ref().is_some_and(|plugin| plugin.source == models::PluginSource::Local);
        let installed_url = installed.as_ref().and_then(&from_installed);
        let catalog_url = || {
            if is_local {
                return None;
            }
            self.known_catalog()
                .and_then(|index| index.plugins.iter().find(|plugin| plugin.name == name).and_then(&from_catalog))
        };
        let url = installed_url
            .or_else(catalog_url)
            .ok_or_else(|| AppError::NotFound(format!("{label} of plugin {name}")))?;
        require_https(&url).map_err(|_| AppError::InvalidInput(format!("the {label} link of {name} is not https")))?;
        Ok(url)
    }

    /// A plugin's icon as a `data:image/svg+xml;base64,...` URL for an `<img>`, or `None`
    /// when it has none or it cannot be fetched (the UI shows its placeholder). The icon is
    /// downloaded once (HTTPS, at most [`icons::MAX_ICON_BYTES`]) and then read from disk,
    /// so it keeps working offline. A failed download is not retried this session.
    ///
    /// # Errors
    /// `InvalidInput` when `name` is not a valid plugin name.
    pub async fn icon_data_url(&self, name: &str) -> AppResult<Option<String>> {
        validate_name(name)?;
        let Some(icon_url) = self.icon_url(name) else { return Ok(None) };
        let cache_file = icons::cached_icon_path(&self.icons_dir, name, &icon_url);
        if let Some(bytes) = icons::read_cached_icon(&cache_file) {
            return Ok(Some(icons::svg_data_url(&bytes)));
        }
        if self.failed_icon_urls.lock().is_ok_and(|failed| failed.contains(&icon_url)) {
            return Ok(None);
        }
        match self.download_icon(&icon_url).await {
            Ok(bytes) => {
                icons::write_cached_icon(&self.icons_dir, name, &cache_file, &bytes);
                Ok(Some(icons::svg_data_url(&bytes)))
            }
            Err(error) => {
                log::warn!("could not fetch the icon of plugin {name}: {error}");
                if let Ok(mut failed) = self.failed_icon_urls.lock() {
                    failed.insert(icon_url);
                }
                Ok(None)
            }
        }
    }

    /// `name -> display_name` of the catalog fetched this session (empty before one), so
    /// installed plugins pick up a curated name the catalog added after they were installed.
    fn session_catalog_display_names(&self) -> HashMap<String, Option<String>> {
        let Ok(catalog) = self.catalog.lock() else { return HashMap::new() };
        let plugins = catalog.as_ref().map(|fetched| fetched.index.plugins.as_slice()).unwrap_or_default();
        plugins.iter().map(|plugin| (plugin.name.clone(), plugin.display_name.clone())).collect()
    }

    /// The icon link of `name`: from the catalog fetched this session when it lists the
    /// plugin, else the saved catalog, else the install record.
    fn icon_url(&self, name: &str) -> Option<String> {
        if self.is_local_plugin(name) {
            return None;
        }
        let from_session_catalog = self.catalog.lock().ok().and_then(|catalog| {
            let plugin = catalog.as_ref()?.index.plugins.iter().find(|plugin| plugin.name == name)?;
            Some(plugin.icon_url.clone())
        });
        let from_saved_catalog = || {
            let icon_urls = self.saved_catalog_icon_urls.get_or_init(|| {
                let index = self.saved_catalog();
                index
                    .map(|index| {
                        index.plugins.iter().map(|plugin| (plugin.name.clone(), plugin.icon_url.clone())).collect()
                    })
                    .unwrap_or_default()
            });
            icon_urls.get(name).cloned()
        };
        let from_install_record = || match settings::install_records(&self.db) {
            Ok(records) => records.get(name).and_then(|record| record.icon_url.clone()),
            Err(error) => {
                log::warn!("could not read the install record of plugin {name}: {error}");
                None
            }
        };
        let icon_url = match from_session_catalog.or_else(from_saved_catalog) {
            Some(listed) => listed,
            None => from_install_record(),
        }?;
        require_https(&icon_url).ok()?;
        // Install records written before the host check may hold any https link.
        catalog::AssetPrefixes(&self.catalog_files.asset_prefixes).allows(&icon_url).then_some(icon_url)
    }

    async fn download_icon(&self, icon_url: &str) -> AppResult<Vec<u8>> {
        require_https(icon_url)?;
        let bytes = self.downloader.fetch(icon_url, icons::MAX_ICON_BYTES, icons::ICON_TIMEOUT, None).await?;
        if !icons::looks_like_svg(&bytes) {
            return Err(AppError::InvalidInput(format!("{icon_url} is not an SVG image")));
        }
        Ok(bytes)
    }

    /// Installs (or reinstalls) `name` from the catalog. Progress goes to `plugin-event`.
    /// `approved` is what the user saw and approved (the catalog entry's permissions on
    /// the install card): a downloaded manifest asking for more is refused, so a catalog
    /// that understates its tarball can never get more than was shown.
    ///
    /// # Errors
    /// `NotFound` when the catalog has no such plugin; `InvalidInput` for a
    /// checksum mismatch, an unsafe archive or a plugin graphrt rejects; `PluginAsksForMore`
    /// (with everything the package asks for) for one asking for more than `approved`;
    /// `Internal` for download / I/O errors. Nothing is installed on error.
    pub async fn install(&self, name: &str, approved: &PluginPermissions) -> AppResult<InstalledPlugin> {
        self.install_with(name, &InstallMode::approved(approved.clone())).await
    }

    /// [`PluginService::install`] with `mode`'s permission limit and progress reporting.
    async fn install_with(&self, name: &str, mode: &InstallMode) -> AppResult<InstalledPlugin> {
        let _change = self.changes.lock().await;
        let result = self.install_from_catalog(name, mode).await;
        let (stage, message) = match &result {
            Ok(_) => (PluginInstallStage::Done, None),
            Err(error) => (PluginInstallStage::Failed, Some(error.to_string())),
        };
        if mode.reports_progress {
            self.send_progress(name, stage, None, message);
        }
        if result.is_ok() {
            // A version that was yanked meanwhile is turned off before anything runs it.
            self.enforce_yanks_locked(None);
            self.events.send(PluginEvent::PluginsChanged);
        }
        result
    }

    /// Installs (or switches an installed plugin to) one version the marketplace pins: an
    /// earlier one or a beta. A yanked version is refused. Auto-update later only moves it to a
    /// newer stable version. `approved` is the limit as for [`PluginService::install`]: what the
    /// person saw after [`PluginService::look_at_version`] and agreed to.
    ///
    /// # Errors
    /// `NotFound` when the marketplace is not in use or does not pin it, `InvalidInput` when it
    /// was yanked; otherwise as [`PluginService::install`].
    pub async fn install_version(
        &self,
        name: &str,
        version: &str,
        approved: &PluginPermissions,
    ) -> AppResult<InstalledPlugin> {
        self.install_with(name, &InstallMode::approved_version(approved.clone(), version)).await
    }

    /// Downloads and checks one marketplace version like [`PluginService::install_version`], then
    /// answers with everything the verified package asks for. Never installs or changes anything.
    ///
    /// # Errors
    /// Always: `PluginAsksForMore` (reason `OnlyLooked`) with what the package asks for when it
    /// passed every check; otherwise as [`PluginService::install_version`] (withdrawn, needs a
    /// newer app, offline...).
    pub async fn look_at_version(&self, name: &str, version: &str) -> AppResult<InstalledPlugin> {
        self.install_with(name, &InstallMode::look_at_version(version)).await
    }

    /// Reinstalls an installed plugin from the catalog's current version.
    ///
    /// `approved` is what the person saw and approved on screen (the permissions the update
    /// asks for, as `--approve-permissions` of graphrt's CLI): an update asking for more than that
    /// is refused and nothing changes. Without it ([`None`]) an update asking for more than the
    /// installed version is refused too, with the reason, so permissions never widen unseen.
    ///
    /// # Errors
    /// `NotFound` when it is not installed; `PluginAsksForMore` for an update that asks for more
    /// than was approved; otherwise as [`PluginService::install`].
    pub async fn update(&self, name: &str, approved: Option<&PluginPermissions>) -> AppResult<InstalledPlugin> {
        let installed = self.snapshot().plugin(name).map(|plugin| plugin.permissions.clone());
        let Some(installed) = installed else {
            return Err(AppError::NotFound(format!("plugin {name}")));
        };
        let mode = match approved {
            Some(approved) => InstallMode::approved(approved.clone()),
            None => InstallMode { reports_progress: true, ..InstallMode::within(installed) },
        };
        self.install_with(name, &mode).await
    }

    async fn install_from_catalog(&self, name: &str, mode: &InstallMode) -> AppResult<InstalledPlugin> {
        if self.is_local_plugin(name) {
            return Err(AppError::InvalidInput(format!(
                "plugin {name} was installed from a folder or archive on this computer; remove it before installing the catalog version"
            )));
        }
        let entry = match &mode.version {
            Some(version) => self.marketplace_entry(name, version).await?,
            None => self.catalog_entry(name).await?,
        };
        if let Some(needed) = app_requirement::newer_app_needed(entry.min_app_version.as_deref(), &self.app_version) {
            log::info!(
                "plugin {name} {} needs a newer app ({:?}); nothing was downloaded",
                entry.version,
                needed.min_version
            );
            return Err(needed.into_error());
        }
        desktop_only::refuse_on_studio(&entry)?;
        let artifact = platforms::install_artifact(&entry, &platforms::current_platform_key())?;
        require_https(artifact.tarball_url)?;
        self.cache_detail_for_install(&entry).await;
        if artifact.size_bytes > MAX_TARBALL_BYTES {
            return Err(AppError::InvalidInput(format!("plugin {name} is larger than the download limit")));
        }
        let max_bytes = if artifact.size_bytes > 0 { artifact.size_bytes } else { MAX_TARBALL_BYTES };
        let report = |stage: PluginInstallStage, bytes: Option<(u64, Option<u64>)>| {
            if mode.reports_progress {
                self.send_progress(name, stage, bytes, None);
            }
        };
        report(PluginInstallStage::Downloading, Some((0, Some(artifact.size_bytes))));
        let progress = mode.reports_progress.then(|| self.progress_callback(name));
        let tarball = self.downloader.fetch(artifact.tarball_url, max_bytes, TARBALL_TIMEOUT, progress).await?;
        report(PluginInstallStage::Verifying, None);
        archive::verify_sha256(&tarball, artifact.sha256)?;
        report(PluginInstallStage::Extracting, None);
        let previous_permissions = self.snapshot().plugin(name).map(|plugin| plugin.permissions.clone());
        let plugins_dir = self.plugins_dir.clone();
        let plugin_name = name.to_owned();
        let permission_limit = mode.permission_limit.clone();
        let expected_version = Some(entry.version.clone());
        let manifest = tokio::task::spawn_blocking(move || {
            let base_registry = crate::flow::builtin_node_registry();
            let checks = install::InstallChecks { base_registry: &base_registry, permission_limit, expected_version };
            install::install_tarball(&plugins_dir, &plugin_name, &tarball, &checks)
        })
        .await
        .map_err(|error| AppError::Internal(format!("the install task stopped: {error}")))??;
        report(PluginInstallStage::Loading, None);
        let new_permissions = PluginPermissions::from(&manifest.manifest.permissions);
        if previous_permissions.is_some_and(|previous| new_permissions.asks_for_more_than(&previous)) {
            log::info!("plugin {name} asks for more permissions after the update; it is no longer trusted");
            settings::set_trusted(&self.db, name, false)?;
        }
        let record = InstallRecord {
            version: manifest.manifest.version.clone(),
            needs_browser: entry.needs_browser,
            readme_url: entry.readme_url.clone(),
            icon_url: entry.icon_url.clone(),
            display_name: entry.display_name.clone(),
            source: source::catalog_entry_source(&entry),
            publisher: entry.publisher.clone(),
            repository_url: entry.repository_url.clone(),
            local_path: None,
        };
        settings::save_install_record(&self.db, name, Some(record))?;
        self.reload();
        self.installed(name)
    }

    /// Removes a plugin, its trust and its settings.
    ///
    /// # Errors
    /// `NotFound` when it is not installed; `Internal` for I/O errors.
    pub async fn remove(&self, name: &str) -> AppResult<()> {
        let _change = self.changes.lock().await;
        validate_name(name)?;
        let requested_env =
            self.snapshot().plugin(name).map(|plugin| plugin.permissions.env.clone()).unwrap_or_default();
        // An MCP preset's server is signed out (tokens revoked) while its record is still there.
        crate::mcp::plugin_servers::sign_out_plugin_server(&self.db, &self.credentials, name).await;
        // The folder of a plugin turned off as harmful may be in quarantine already.
        let quarantined = !self.plugins_dir.join(name).exists() && malware_yank::is_turned_off(&self.plugins_dir, name);
        if !quarantined {
            install::remove_plugin_dir(&self.plugins_dir, name)?;
        }
        malware_yank::forget(&self.plugins_dir, name)?;
        for variable in requested_env {
            if let Err(error) = self.credentials.delete_plugin_config(name, &variable) {
                log::warn!("could not delete the {variable} setting of plugin {name}: {error}");
            }
        }
        settings::set_trusted(&self.db, name, false)?;
        settings::save_install_record(&self.db, name, None)?;
        // A later install asks before every tool again.
        tool_approvals::forget_plugin(&self.db, name)?;
        self.reload();
        self.events.send(PluginEvent::PluginsChanged);
        Ok(())
    }

    /// Settings › Delete all data: removes every installed plugin and the
    /// `plugin-data` folder (browser profiles such as a WhatsApp Web login),
    /// and with `remove_settings` also each plugin's keychain settings.
    /// Trust records go with the settings table, which the caller empties.
    /// Returns how many plugins were removed; failures are logged per plugin.
    pub async fn remove_all(&self, remove_settings: bool) -> usize {
        let _change = self.changes.lock().await;
        let snapshot = self.snapshot();
        let mut removed_count = 0;
        for plugin_dir in host::plugin_dirs(&self.plugins_dir) {
            let Some(name) = plugin_dir.file_name().and_then(|file_name| file_name.to_str()).map(str::to_owned) else {
                continue;
            };
            if remove_settings {
                let requested_env =
                    snapshot.plugin(&name).map(|plugin| plugin.permissions.env.clone()).unwrap_or_default();
                for variable in requested_env {
                    if let Err(error) = self.credentials.delete_plugin_config(&name, &variable) {
                        log::warn!("could not delete the {variable} setting of plugin {name}: {error}");
                    }
                }
            }
            match install::remove_plugin_dir(&self.plugins_dir, &name) {
                Ok(()) => removed_count += 1,
                Err(error) => log::warn!("could not remove plugin {name}: {error}"),
            }
        }
        if remove_settings {
            // A plugin in quarantine has no folder in the loop above, and its settings go too.
            for plugin in snapshot.plugins.iter().filter(|plugin| plugin.turned_off) {
                for variable in &plugin.permissions.env {
                    if let Err(error) = self.credentials.delete_plugin_config(&plugin.name, variable) {
                        log::warn!("could not delete the {variable} setting of plugin {}: {error}", plugin.name);
                    }
                }
            }
        }
        removed_count += malware_yank::remove_all(&self.plugins_dir);
        if let Err(error) = std::fs::remove_dir_all(&self.plugin_data_dir) {
            if error.kind() != std::io::ErrorKind::NotFound {
                log::warn!("could not remove the plugin data folder: {error}");
            }
        }
        self.reload();
        self.events.send(PluginEvent::PluginsChanged);
        removed_count
    }

    /// Trusts or stops trusting a plugin: trusted plugins receive their
    /// settings and plaintext secrets. Trusting needs `approved`, the permissions the
    /// user saw when approving (the trust toggle or requirement card), and is refused
    /// when the installed manifest asks for more. Untrusting needs no approval.
    ///
    /// # Errors
    /// `NotFound` when it is not installed; `InvalidInput` when trusting without
    /// `approved` or the installed manifest asks for more than `approved`.
    pub async fn set_trusted(
        &self,
        name: &str,
        trusted: bool,
        approved: Option<&PluginPermissions>,
    ) -> AppResult<InstalledPlugin> {
        let _change = self.changes.lock().await;
        self.require_installed(name)?;
        if trusted {
            self.require_approved(name, approved)?;
        }
        settings::set_trusted(&self.db, name, trusted)?;
        self.reload();
        self.events.send(PluginEvent::PluginsChanged);
        self.installed(name)
    }

    /// Stores a setting the plugin requests (`permissions.env`) in the keychain.
    ///
    /// # Errors
    /// `NotFound` when it is not installed; `InvalidInput` when the plugin does
    /// not request `variable` or `value` is empty.
    pub async fn set_config(&self, name: &str, variable: &str, value: &str) -> AppResult<InstalledPlugin> {
        let _change = self.changes.lock().await;
        self.require_requested(name, variable)?;
        let value = self.checked_setting_value(name, variable, value)?;
        self.credentials.set_plugin_config(name, variable, &value)?;
        self.reload();
        self.installed(name)
    }

    /// `value` as it is saved for `variable`: checked by the setting's kind (a folder is
    /// created when missing, see `setting_value.rs`).
    fn checked_setting_value(&self, name: &str, variable: &str, value: &str) -> AppResult<String> {
        let snapshot = self.snapshot();
        let declarations = snapshot
            .plugin(name)
            .map(|plugin| self.setting_declarations(plugin, self.is_local_plugin(name)))
            .unwrap_or_default();
        let profile = setting_spec::profile(variable, &declarations);
        setting_value::prepare_value(&profile, value, crate::local_cli::detect::home_dir().as_deref())
    }

    /// Removes a stored setting.
    ///
    /// # Errors
    /// As [`PluginService::set_config`].
    pub async fn delete_config(&self, name: &str, variable: &str) -> AppResult<InstalledPlugin> {
        let _change = self.changes.lock().await;
        self.require_requested(name, variable)?;
        self.credentials.delete_plugin_config(name, variable)?;
        self.reload();
        self.installed(name)
    }

    /// Runs one node kind the plugin declares, once, and returns its outputs
    /// (e.g. `whatsapp-web.login` to show the QR window). Trusted plugins only.
    ///
    /// # Errors
    /// See `action::action_document` and `action::run_action`.
    pub async fn run_action(&self, name: &str, kind: &str, config: serde_json::Value) -> AppResult<PluginActionResult> {
        let snapshot = self.snapshot();
        let document = action::action_document(&snapshot, name, kind, config)?;
        let outcome = action::run_action(&snapshot, crate::flow::builtin_node_registry(), &document).await;
        self.record_session_report(name, kind, &outcome);
        Ok(PluginActionResult { outputs: outcome.result? })
    }

    /// Runs the status action of a session plugin (`whatsapp-web.get_status`), which also
    /// stores the state it reports, and returns that state.
    ///
    /// # Errors
    /// `InvalidInput` when `name` has no session; the action's errors otherwise.
    pub async fn check_session(&self, name: &str) -> AppResult<session::SessionState> {
        let kind = session::status_kind(name)
            .ok_or_else(|| AppError::InvalidInput(format!("plugin {name} has no account session to check")))?;
        let result = self.run_action(name, kind, serde_json::Value::Null).await?;
        Ok(session::state_from_outputs(name, kind, &result.outputs).unwrap_or(session::SessionState::Unknown))
    }

    /// Stores the session state a session plugin's action reported (or failed with).
    fn record_session_report(&self, name: &str, kind: &str, outcome: &action::ActionOutcome) {
        let reported = match &outcome.result {
            Ok(outputs) => session::state_from_outputs(name, kind, outputs),
            Err(_) => {
                outcome.failure_type.as_deref().and_then(|error_type| session::state_from_failure(name, error_type))
            }
        };
        let Some(state) = reported else { return };
        if let Err(error) = session::save_session(&self.db, name, state) {
            log::warn!("could not record the session state of plugin {name}: {error}");
        }
    }

    pub fn browser_runtime_status(&self) -> BrowserRuntimeStatus {
        self.node_runtime.browser_runtime_status()
    }

    /// Whether Chromium is ready for the installed plugin `name`: the build its own Playwright expects.
    ///
    /// # Errors
    /// `NotFound` when the plugin is not installed.
    pub fn browser_status_for_plugin(&self, name: &str) -> AppResult<BrowserRuntimeStatus> {
        self.require_installed(name)?;
        let plugin_dir = self.plugins_dir.join(name);
        Ok(self
            .node_runtime
            .browser_runtime_status_for(&plugin_dir)
            .unwrap_or_else(|_| self.node_runtime.browser_runtime_status()))
    }

    /// Downloads the Chromium build the installed plugin `name` needs (what `node
    /// node_modules/playwright/cli.js install chromium` does in its folder). Progress goes to
    /// `node-runtime-event`; a plugin that already has its browser returns at once.
    ///
    /// # Errors
    /// `NotFound` when the plugin is not installed; otherwise as `NodeRuntime::install_browser_runtime_for`
    /// (the plugin runtime missing, no Playwright in the plugin, a failed download).
    pub async fn install_browser_for_plugin(&self, name: &str) -> AppResult<()> {
        self.require_installed(name)?;
        self.node_runtime.install_browser_runtime_for(&self.plugins_dir.join(name)).await
    }

    /// Whether the plugin runtime (Node) is installed.
    pub fn plugin_runtime_status(&self) -> PluginRuntimeStatus {
        self.node_runtime.node_runtime_status()
    }

    /// After the plugin runtime was installed or removed: rebuilds the host (it resolves
    /// Node again) and tells the screens to refresh.
    pub fn plugin_runtime_changed(&self) {
        self.reload();
        self.events.send(PluginEvent::PluginsChanged);
    }

    /// Whether `name` was sideloaded (its install record says `local`). An unreadable
    /// record counts as local, so a catalog update never replaces it by mistake.
    fn is_local_plugin(&self, name: &str) -> bool {
        match settings::install_records(&self.db) {
            Ok(records) => records.get(name).is_some_and(InstallRecord::is_local),
            Err(error) => {
                log::warn!("could not read the install record of plugin {name}: {error}");
                true
            }
        }
    }

    /// The installed plugins that catalog versions apply to: every one except sideloaded
    /// plugins, which are never matched against catalog updates (or auto-updated).
    pub(super) fn catalog_matched_plugins(&self) -> Vec<host::PluginState> {
        let local_names: HashSet<String> = match settings::install_records(&self.db) {
            Ok(records) => records.into_iter().filter(|(_, record)| record.is_local()).map(|(name, _)| name).collect(),
            Err(error) => {
                log::warn!("could not read the plugin install records; no catalog updates are offered: {error}");
                return Vec::new();
            }
        };
        self.snapshot()
            .plugins
            .iter()
            .filter(|plugin| !local_names.contains(&plugin.name) && !plugin.turned_off)
            .cloned()
            .collect()
    }

    fn require_installed(&self, name: &str) -> AppResult<()> {
        validate_name(name)?;
        match self.snapshot().plugin(name) {
            Some(_) => Ok(()),
            None => Err(AppError::NotFound(format!("plugin {name}"))),
        }
    }

    /// `InvalidInput` unless the installed manifest of `name` asks for nothing beyond `approved`.
    fn require_approved(&self, name: &str, approved: Option<&PluginPermissions>) -> AppResult<()> {
        let Some(approved) = approved else {
            return Err(AppError::InvalidInput(format!(
                "approve what plugin {name} asks for before trusting it; it was not trusted"
            )));
        };
        let requested = self.snapshot().plugin(name).map(|plugin| plugin.permissions.clone()).unwrap_or_default();
        let beyond = requested.requests_beyond(approved);
        if beyond.is_empty() {
            return Ok(());
        }
        log::warn!("refused to trust plugin {name}: it asks for more than was approved ({})", beyond.join(", "));
        Err(AppError::InvalidInput(format!(
            "plugin {name} asks for more than you approved ({}); it was not trusted. Look at what it asks for again and approve it",
            beyond.join(", ")
        )))
    }

    fn require_requested(&self, name: &str, variable: &str) -> AppResult<()> {
        self.require_installed(name)?;
        let snapshot = self.snapshot();
        let requested =
            snapshot.plugin(name).is_some_and(|plugin| plugin.permissions.env.iter().any(|env| env == variable));
        if requested {
            Ok(())
        } else {
            Err(AppError::InvalidInput(format!("plugin {name} does not use a setting named {variable}")))
        }
    }

    fn send_progress(
        &self,
        name: &str,
        stage: PluginInstallStage,
        bytes: Option<(u64, Option<u64>)>,
        message: Option<String>,
    ) {
        self.events.send(PluginEvent::InstallProgress {
            name: name.to_owned(),
            stage,
            received_bytes: bytes.map(|(received, _)| received),
            total_bytes: bytes.and_then(|(_, total)| total).filter(|total| *total > 0),
            message,
        });
    }

    /// Download progress events, at most one per [`PROGRESS_STEP_BYTES`].
    fn progress_callback(&self, name: &str) -> ProgressCallback {
        let events = self.events.clone();
        let name = name.to_owned();
        let last_reported = AtomicU64::new(0);
        Arc::new(move |received, total| {
            let previous = last_reported.load(Ordering::Relaxed);
            let finished = total.is_some_and(|total| received >= total);
            if received.saturating_sub(previous) < PROGRESS_STEP_BYTES && !finished {
                return;
            }
            last_reported.store(received, Ordering::Relaxed);
            events.send(PluginEvent::InstallProgress {
                name: name.clone(),
                stage: PluginInstallStage::Downloading,
                received_bytes: Some(received),
                total_bytes: total,
                message: None,
            });
        })
    }
}

fn validate_name(name: &str) -> AppResult<()> {
    if graphrt_plugin::is_valid_name(name) {
        Ok(())
    } else {
        Err(AppError::InvalidInput(format!("`{name}` is not a valid plugin name")))
    }
}

/// How an MCP preset signs in, as the Plugins screen names it.
fn auth_name(auth: graphrt_plugin::McpAuth) -> &'static str {
    match auth {
        graphrt_plugin::McpAuth::None => "none",
        graphrt_plugin::McpAuth::Bearer => "bearer",
        graphrt_plugin::McpAuth::Oauth => "oauth",
    }
}
