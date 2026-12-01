//! Python environments of process plugins (`environment` in the manifest, graphrt#233/#239):
//! graphrt's own provider (`graphrt_cli::plugin_env::UvEnvironments`, a pinned `uv` whose
//! SHA-256 is compiled into graphrt) prepares the interpreter and the locked packages under
//! `<app data>/runtimes`, the app's data folder, not `~/.graphrt`.
//!
//! Preparing downloads (uv, a Python build, the packages: a few minutes the first time), so the
//! app does it only when the person asks for it, with its own progress line: the Import wizard
//! and "Approve and reload" call [`PluginService::prepare_project_environment`]. Loading plugins
//! (start-up, every install) uses an *offline* provider that only finds what is prepared, so a
//! plugin whose environment is missing fails to load with a message saying how to prepare it,
//! and the app never downloads in the background.

use std::path::{Path, PathBuf};
use std::sync::Arc;

use graphrt_cli::plugin_env::UvEnvironments;
use graphrt_plugin::{EnvironmentProvider, LoadedManifest, Runtime};
use serde::Serialize;

use super::PluginService;
use crate::error::{AppError, AppResult};

/// Folder under the app data folder holding uv, Python builds, the package cache and the environments.
pub(super) const RUNTIMES_DIR_NAME: &str = "runtimes";

/// `GRAPHRT_UV`: a `uv` to use instead of the pinned release (hosts without a pinned release).
fn uv_override() -> Option<PathBuf> {
    std::env::var_os(graphrt_cli::plugin_env::UV_ENV).filter(|value| !value.is_empty()).map(PathBuf::from)
}

/// The provider plugin loading uses: finds prepared environments, never downloads.
pub(super) fn offline_provider(runtimes_dir: &Path) -> Arc<dyn EnvironmentProvider> {
    Arc::new(UvEnvironments::new(runtimes_dir.to_path_buf(), true, uv_override()))
}

/// What preparing an environment did.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PreparedEnvironment {
    pub plugin: String,
    /// E.g. `python 3.12.13`.
    pub label: String,
}

/// The environment `folder`'s plugin declares, `None` for a plugin without one.
///
/// # Errors
/// `InvalidInput` for a folder that is not a plugin.
pub(crate) fn declared(folder: &Path) -> AppResult<Option<(LoadedManifest, graphrt_plugin::Environment)>> {
    let manifest = LoadedManifest::from_dir(folder)
        .map_err(|error| AppError::InvalidInput(format!("{} is not a graphrt plugin: {error}", folder.display())))?;
    let environment = match &manifest.manifest.runtime {
        Runtime::Process(process) => process.environment.clone(),
        _ => None,
    };
    Ok(environment.map(|environment| (manifest, environment)))
}

impl PluginService {
    /// Prepares (downloading when needed) the Python environment the plugin in `folder` declares.
    /// Returns `None` for a plugin without one. Runs on a blocking thread; one at a time.
    ///
    /// # Errors
    /// `InvalidInput` in plain words with graphrt's reason (no network, a package without a wheel,
    /// a hash that does not match, ...).
    pub async fn prepare_project_environment(&self, folder: &Path) -> AppResult<Option<PreparedEnvironment>> {
        let folder = folder.to_path_buf();
        let root = self.runtimes_dir.clone();
        tokio::task::spawn_blocking(move || -> AppResult<Option<PreparedEnvironment>> {
            let Some((manifest, environment)) = declared(&folder)? else { return Ok(None) };
            let plugin = manifest.manifest.name.clone();
            let provider = UvEnvironments::new(root, false, uv_override());
            provider.prepare(&manifest, &environment).map_err(|why| {
                AppError::InvalidInput(format!(
                    "the {} of plugin {plugin} could not be prepared: {why}",
                    environment.label()
                ))
            })?;
            log::info!("prepared the {} of plugin {plugin}", environment.label());
            Ok(Some(PreparedEnvironment { plugin, label: environment.label() }))
        })
        .await
        .map_err(|error| AppError::Internal(format!("the preparation stopped: {error}")))?
    }
}
