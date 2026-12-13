//! A plugin with a process of its own, for a job that needs several calls on the same process
//! and its own settings (the browser recorder: the recording lives in the memory of the plugin
//! process, and the sites it may act on are chosen by the person for this one recording).
//!
//! The plugin also gets the app's display variables (`DISPLAY`, `WAYLAND_DISPLAY`, ...), which a plugin
//! process otherwise starts without, because the recorder opens a window on the person's screen.
//!
//! The shared process of the published snapshot cannot be used: it starts with the settings
//! stored in the keychain, and a settings change replaces it. An [`IsolatedPlugin`] builds its
//! own graphrt host from the manifest the snapshot was built from (see `run_env`), with the
//! given values on top, and keeps it. The process starts on the first call and stops when the
//! value is dropped.
//!
//! Like every action, it runs only for a trusted plugin that declares the node kind.

use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;

use graphrt_core::tool::ToolRegistry;

use super::run_env::{self, PluginEnv, RunPluginEnv, RunPlugins};
use super::{action, PluginService};
use crate::error::{AppError, AppResult};

/// One plugin with a process of its own (see the module docs).
pub struct IsolatedPlugin {
    name: String,
    /// The plugins as they were when this process was made (what the action checks read).
    snapshot: super::host::SharedSnapshot,
    registry: graphrt_core::Registry,
    /// Held so the process stays alive; also lets `malware_yank` stop it.
    _live: Option<Arc<super::malware_yank::LiveHost>>,
}

impl std::fmt::Debug for IsolatedPlugin {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.debug_struct("IsolatedPlugin").field("name", &self.name).finish()
    }
}

impl PluginService {
    /// A process of plugin `name` of its own, started with `values` on top of the settings the
    /// person stored (a value here wins).
    ///
    /// # Errors
    /// `NotFound` for an unknown plugin; `InvalidInput` when it is not loaded, not trusted, or
    /// does not ask for one of the variables.
    pub fn isolated(&self, name: &str, values: BTreeMap<String, String>) -> AppResult<IsolatedPlugin> {
        let snapshot = self.snapshot();
        let plugin = snapshot.plugin(name).ok_or_else(|| AppError::NotFound(format!("plugin {name}")))?;
        if let Some(error) = &plugin.load_error {
            return Err(AppError::InvalidInput(format!("plugin {name} is not loaded: {error}")));
        }
        if !plugin.trusted {
            return Err(AppError::InvalidInput(format!("trust {name} before running its actions")));
        }
        let mut project = PluginEnv::new();
        project.insert(name.to_owned(), values);
        let env = RunPluginEnv { project, defaults: PluginEnv::new() };
        let own = run_env::run_plugins_with_windows(
            &snapshot,
            &env,
            crate::flow::builtin_node_registry(),
            &BTreeSet::from([name.to_owned()]),
        )?;
        let (registry, live) = match own {
            Some(RunPlugins { registry, tools: _, live }) => (registry, live),
            // The stored settings already say the same: the shared process is as good.
            None => {
                let mut registry = crate::flow::builtin_node_registry();
                snapshot.register_nodes(&mut registry);
                (registry, None)
            }
        };
        Ok(IsolatedPlugin { name: name.to_owned(), snapshot, registry, _live: live })
    }
}

impl IsolatedPlugin {
    /// Runs node kind `kind` of the plugin once on this process and returns its outputs.
    ///
    /// # Errors
    /// As [`PluginService::run_action`].
    pub async fn run(
        &self,
        kind: &str,
        config: serde_json::Value,
    ) -> AppResult<serde_json::Map<String, serde_json::Value>> {
        let document = action::action_document(&self.snapshot, &self.name, kind, config)?;
        action::run_action_with(&self.registry, ToolRegistry::new(), &document).await.result
    }
}
