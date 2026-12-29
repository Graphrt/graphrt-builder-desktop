//! Plugin commands (the Plugins page and screen 05). Install progress and
//! load errors arrive as `plugin-event` Tauri events (see `plugins::events`).
//! Setting values go into the keychain and are never returned.

use crate::host::State;

use crate::error::AppResult;
use crate::node_runtime::BrowserRuntimeStatus;
use crate::plugins::auto_update::{PluginAutoUpdate, PluginBulkUpdateSummary};
use crate::plugins::marketplace::PluginVersionInfo;
use crate::plugins::models::{
    InstalledPlugin, PluginActionResult, PluginCatalog, PluginNodeInfo, PluginPermissions, PluginTemplateInfo,
};
use crate::plugins::requirements::PluginRequirement;
use crate::plugins::session::SessionState;
use crate::state::AppState;
use crate::storage::models::Agent;

#[crate::host::command]
pub async fn list_plugin_catalog(state: State<'_, AppState>, refresh: Option<bool>) -> AppResult<PluginCatalog> {
    state.plugins.catalog(refresh.unwrap_or(false)).await
}

/// The steps a catalog plugin adds, with descriptions, for its plugin page. Catalog v2
/// keeps them in a per-version detail file, fetched now when it is not saved yet.
#[crate::host::command]
pub async fn list_plugin_catalog_steps(state: State<'_, AppState>, name: String) -> AppResult<Vec<PluginNodeInfo>> {
    state.plugins.catalog_plugin_nodes(name.trim()).await
}

#[crate::host::command]
pub fn list_installed_plugins(state: State<'_, AppState>) -> AppResult<Vec<InstalledPlugin>> {
    state.plugins.list_installed()
}

/// Starter prompts of the installed plugins, for the New agent screen.
#[crate::host::command]
pub fn list_plugin_templates(state: State<'_, AppState>) -> Vec<PluginTemplateInfo> {
    state.plugins.templates()
}

/// Makes an agent from a ready-made workflow an installed plugin ships, without a model.
/// The workflow is the plugin's own copy, checked again here; the page only names it.
#[crate::host::command]
pub fn create_agent_from_plugin_template(
    state: State<'_, AppState>,
    plugin: String,
    template_id: String,
) -> AppResult<Agent> {
    state.plugins.create_ready_agent(plugin.trim(), template_id.trim())
}

/// `permissions` is what the install card showed and the user approved; a downloaded
/// plugin asking for more is refused.
#[crate::host::command]
pub async fn install_plugin(
    state: State<'_, AppState>,
    name: String,
    permissions: PluginPermissions,
) -> AppResult<InstalledPlugin> {
    state.plugins.install(name.trim(), &permissions).await
}

/// Installs a plugin from a folder or `.tar.gz` on this computer (Developer mode only).
/// `replace` confirms replacing a plugin of the same name installed from the catalog.
#[crate::host::command]
pub async fn install_local_plugin(
    state: State<'_, AppState>,
    path: String,
    replace: Option<bool>,
) -> AppResult<InstalledPlugin> {
    state.plugins.install_local(&path, replace.unwrap_or(false)).await
}

/// Every version the marketplace has of a plugin (earlier ones, betas, withdrawn ones), for
/// its page. Empty when the marketplace is not in use.
#[crate::host::command]
pub async fn list_plugin_versions(state: State<'_, AppState>, name: String) -> AppResult<Vec<PluginVersionInfo>> {
    state.plugins.plugin_versions(name.trim()).await
}

/// Installs one version from the marketplace (an earlier one or a beta); a withdrawn one is
/// refused. `permissions` is what the person approved; a package asking for more is refused
/// with `plugin_asks_for_more` and everything it asks for, so the page can ask again. Without
/// `permissions` it only looks: the package is downloaded and checked, nothing is installed, and
/// the answer is always `plugin_asks_for_more` with what it asks for.
#[crate::host::command]
pub async fn install_plugin_version(
    state: State<'_, AppState>,
    name: String,
    version: String,
    permissions: Option<PluginPermissions>,
) -> AppResult<InstalledPlugin> {
    match permissions {
        Some(permissions) => state.plugins.install_version(name.trim(), version.trim(), &permissions).await,
        None => state.plugins.look_at_version(name.trim(), version.trim()).await,
    }
}

/// Plugin names matching `query` in the marketplace's order; empty offline (the page then
/// filters its own list).
#[crate::host::command]
pub async fn search_plugin_catalog(state: State<'_, AppState>, query: String) -> AppResult<Vec<String>> {
    Ok(state.plugins.search_catalog_names(&query).await)
}

/// Updates a plugin to the catalog's version. An update that asks for more permissions is only
/// installed with `permissions`, what the person saw and approved on screen (graphrt's
/// `--approve-permissions`); without them it is refused with the reason.
#[crate::host::command]
pub async fn update_plugin(
    state: State<'_, AppState>,
    name: String,
    permissions: Option<PluginPermissions>,
) -> AppResult<InstalledPlugin> {
    state.plugins.update(name.trim(), permissions.as_ref()).await
}

/// "Update all": installs every pending update that asks for no new permissions.
#[crate::host::command]
pub async fn update_all_plugins(state: State<'_, AppState>) -> AppResult<PluginBulkUpdateSummary> {
    state.plugins.update_all_ready().await
}

/// Plugins updated automatically, newest first (Home's "Updated automatically" line).
#[crate::host::command]
pub fn list_plugin_auto_updates(state: State<'_, AppState>) -> AppResult<Vec<PluginAutoUpdate>> {
    state.plugins.recent_auto_updates()
}

#[crate::host::command]
pub async fn remove_plugin(state: State<'_, AppState>, name: String) -> AppResult<()> {
    state.plugins.remove(name.trim()).await
}

/// Trusting grants the plugin its requested settings and plaintext secrets. Trusting needs
/// `permissions`, what the user saw and approved; it is refused when the installed plugin
/// asks for more.
#[crate::host::command]
pub async fn set_plugin_trusted(
    state: State<'_, AppState>,
    name: String,
    trusted: bool,
    permissions: Option<PluginPermissions>,
) -> AppResult<InstalledPlugin> {
    state.plugins.set_trusted(name.trim(), trusted, permissions.as_ref()).await
}

/// Lets one tool of a plugin that sends, pays or changes something run without asking first,
/// in every agent, or makes it ask again.
#[crate::host::command]
pub async fn set_plugin_tool_runs_without_asking(
    state: State<'_, AppState>,
    name: String,
    tool: String,
    runs_without_asking: bool,
) -> AppResult<InstalledPlugin> {
    state.plugins.set_tool_runs_without_asking(name.trim(), &tool, runs_without_asking).await
}

#[crate::host::command]
pub async fn set_plugin_config(
    state: State<'_, AppState>,
    name: String,
    variable: String,
    value: String,
) -> AppResult<InstalledPlugin> {
    state.plugins.set_config(name.trim(), variable.trim(), &value).await
}

#[crate::host::command]
pub async fn delete_plugin_config(
    state: State<'_, AppState>,
    name: String,
    variable: String,
) -> AppResult<InstalledPlugin> {
    state.plugins.delete_config(name.trim(), variable.trim()).await
}

/// Opens a plugin's README (from its manifest or the catalog) in the default browser.
#[crate::host::command]
pub fn open_plugin_readme(state: State<'_, AppState>, name: String) -> AppResult<()> {
    let url = state.plugins.readme_url(name.trim())?;
    crate::crash_reports::sharing::open_in_browser(&url)
}

/// Opens a plugin's source repository (from the catalog, saved at install time) in the default browser.
#[crate::host::command]
pub fn open_plugin_repository(state: State<'_, AppState>, name: String) -> AppResult<()> {
    let url = state.plugins.repository_url(name.trim())?;
    crate::crash_reports::sharing::open_in_browser(&url)
}

/// A plugin's icon as a `data:image/svg+xml;base64,...` URL, or `null` when it has none or
/// it cannot be fetched. Downloaded once and cached on disk; render it only with `<img>`.
#[crate::host::command]
pub async fn get_plugin_icon(state: State<'_, AppState>, name: String) -> AppResult<Option<String>> {
    state.plugins.icon_data_url(name.trim()).await
}

/// Whether Chromium is installed (`install_browser_runtime` lives in `commands::node_runtime`).
#[crate::host::command]
pub fn browser_runtime_status(state: State<'_, AppState>) -> BrowserRuntimeStatus {
    state.plugins.browser_runtime_status()
}

/// Whether Chromium is ready for one installed plugin (the build its own Playwright expects).
#[crate::host::command]
pub fn plugin_browser_status(state: State<'_, AppState>, name: String) -> AppResult<BrowserRuntimeStatus> {
    state.plugins.browser_status_for_plugin(name.trim())
}

/// Downloads the Chromium an installed plugin needs, right after it was installed from the catalog.
/// Progress arrives as `node-runtime-event`; the plugin stays installed when the download fails.
#[crate::host::command]
pub async fn install_plugin_browser(state: State<'_, AppState>, name: String) -> AppResult<()> {
    state.plugins.install_browser_for_plugin(name.trim()).await
}

/// Runs one node kind a trusted plugin declares (e.g. `whatsapp-web.login`).
#[crate::host::command]
pub async fn run_plugin_action(
    state: State<'_, AppState>,
    name: String,
    kind: String,
    config: Option<serde_json::Value>,
) -> AppResult<PluginActionResult> {
    state.plugins.run_action(name.trim(), kind.trim(), config.unwrap_or(serde_json::Value::Null)).await
}

/// Asks a session plugin (`whatsapp-web`) whether its account is linked, stores the
/// answer for the readiness checks and returns it (`linked`, `not_linked` or `unknown`).
#[crate::host::command]
pub async fn check_plugin_session(state: State<'_, AppState>, name: String) -> AppResult<SessionState> {
    state.plugins.check_session(name.trim()).await
}

/// What the agent's current workflow needs from plugins (installed or not),
/// for the build chat. Fetches the catalog first when this session has not
/// (bounded wait; the saved copy is used offline).
#[crate::host::command]
pub async fn list_agent_plugin_requirements(
    state: State<'_, AppState>,
    agent_id: String,
) -> AppResult<Vec<PluginRequirement>> {
    let agent = state.db.get_agent(agent_id.trim())?;
    state.plugins.refresh_catalog_for_builder().await;
    // An imported project's `plugin_env` gives settings for its runs.
    let project_values = crate::projects::plugin_env_of(&state.db, &agent.id);
    state.plugins.requirements_with(&agent.flow_yaml, &project_values)
}
