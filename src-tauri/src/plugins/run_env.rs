//! Settings some plugins get for one run only, without touching the settings kept in the
//! keychain:
//!
//! - an imported project's `plugin_env` (graphrt.yaml, graphrt#257): its values win over the
//!   plugin's settings, like `graphrt run` gives them;
//! - the folder of an agent made in the app, for the plugins that read and write local files
//!   (`duckdb`, `pptx-template`, ...): used only for a folder setting the person left empty.
//!
//! A plugin process gets its environment when it starts, so such a run cannot use the shared
//! process of the published snapshot (`active`). It gets its own: the plugins whose settings
//! differ are added to a new graphrt `PluginHost` from the manifests the snapshot was built
//! from, and their node kinds and tools replace the shared ones in that run's registries. Its
//! processes start on the first step that needs them and stop when the run's engine is
//! dropped. The other plugins keep their shared process.
//!
//! A value only reaches a plugin that asks for that variable (`permissions.env`). The values
//! do not come from the keychain (the project's own file, or a folder the app chose), so,
//! unlike keychain settings, they also reach a plugin the person has not trusted: trust guards
//! what the person stored in the app.

use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;
use std::sync::Arc;

use graphrt_core::tool::ToolRegistry;
use graphrt_plugin::{LoadedManifest, PluginHost, Runtime};

use super::host::PluginSnapshot;
use crate::error::{AppError, AppResult};

/// Variables of plugins, by plugin name (graphrt's `PluginEnv`).
pub type PluginEnv = BTreeMap<String, BTreeMap<String, String>>;

/// The plugin settings of one run (see the module docs).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct RunPluginEnv {
    /// `plugin_env` of an imported project: wins over the plugin's settings.
    pub project: PluginEnv,
    /// Used only where the plugin has no value (the person set none).
    pub defaults: PluginEnv,
    /// Plugins that open a window on the person's screen in this run (a test run the person watches):
    /// they get the app's display variables and a process of their own.
    pub windows: BTreeSet<String>,
}

impl RunPluginEnv {
    pub fn is_empty(&self) -> bool {
        self.windows.is_empty() && self.project.values().chain(self.defaults.values()).all(BTreeMap::is_empty)
    }
}

/// The node kinds and tools of the plugins whose settings differ in one run.
pub(crate) struct RunPlugins {
    /// The app's node registry, those plugins' kinds replaced.
    pub registry: graphrt_core::Registry,
    /// Those plugins' tool providers (they replace the shared ones).
    pub tools: ToolRegistry,
    /// Their own processes, which `malware_yank` stops like the shared ones.
    pub live: Option<std::sync::Arc<super::malware_yank::LiveHost>>,
}

/// The registries of a run with `env`; `None` when no installed plugin gets another value.
///
/// # Errors
/// `InvalidInput` when the project names a variable its plugin does not ask for (a typo would
/// otherwise go unnoticed), or the plugin cannot be added again.
pub(crate) fn run_plugins(env: &RunPluginEnv) -> AppResult<Option<RunPlugins>> {
    if env.is_empty() {
        return Ok(None);
    }
    let Some(snapshot) = super::active::current() else { return Ok(None) };
    run_plugins_with_windows(&snapshot, env, crate::flow::node_registry(), &env.windows)
}

/// Variables that tell a program which screen to open a window on (X11, Wayland). A plugin
/// process otherwise starts without them, so a browser window cannot open on Linux.
const DISPLAY_VARIABLES: [&str; 5] =
    ["DISPLAY", "XAUTHORITY", "WAYLAND_DISPLAY", "XDG_RUNTIME_DIR", "XDG_SESSION_TYPE"];

/// `manifest` with the app's own display variables (those that are set), so a window the plugin opens
/// shows on the person's screen.
fn with_display(mut manifest: LoadedManifest) -> AppResult<LoadedManifest> {
    let name = manifest.manifest.name.clone();
    let Runtime::Process(process) = &mut manifest.manifest.runtime else {
        return Err(AppError::InvalidInput(format!("{name} is not a plugin that runs as a process")));
    };
    for variable in DISPLAY_VARIABLES {
        if let Some(value) = crate::child_env::host_var(variable).and_then(|value| value.into_string().ok()) {
            process.env.insert(variable.to_owned(), value);
        }
    }
    Ok(manifest)
}

/// [`run_plugins`] on a given snapshot, and the plugins in `windows` also get the app's display variables (they open
/// a window on the person's screen: the recorder, a login window). Such a plugin always gets a
/// process of its own, even without other settings.
pub(super) fn run_plugins_with_windows(
    snapshot: &PluginSnapshot,
    env: &RunPluginEnv,
    base_registry: graphrt_core::Registry,
    windows: &BTreeSet<String>,
) -> AppResult<Option<RunPlugins>> {
    let names: BTreeSet<&String> = env.project.keys().chain(env.defaults.keys()).chain(windows.iter()).collect();
    let mut changed = Vec::new();
    for name in names {
        let Some(prepared) = snapshot.build.prepared.get(name) else {
            // Not installed (a run that uses it stops at the missing plugins check) or not loaded.
            log::info!("settings for plugin {name}, which is not loaded: ignored for this run");
            continue;
        };
        let requested = snapshot.plugin(name).map(|plugin| plugin.permissions.env.as_slice()).unwrap_or_default();
        let empty = BTreeMap::new();
        let project = env.project.get(name).unwrap_or(&empty);
        let defaults = env.defaults.get(name).unwrap_or(&empty);
        let mut manifest = with_values(prepared, requested, project, defaults)?;
        if windows.contains(name) {
            manifest = Some(with_display(manifest.unwrap_or_else(|| prepared.clone()))?);
        }
        if let Some(manifest) = manifest {
            changed.push(manifest);
        }
    }
    if changed.is_empty() {
        return Ok(None);
    }
    let mut host = PluginHost::new().with_trusted(snapshot.build.trusted.iter().cloned());
    if let Some(environments) = &snapshot.build.environments {
        host = host.with_environments(environments.clone());
    }
    for manifest in changed {
        let name = manifest.manifest.name.clone();
        host.add(manifest).map_err(|error| AppError::InvalidInput(format!("plugin {name}: {error}")))?;
    }
    let mut own = graphrt_core::Registry::new();
    let mut tools = ToolRegistry::new();
    host.register(&mut own, &mut tools).map_err(|error| AppError::InvalidInput(error.to_string()))?;
    // graphrt refuses to register a kind twice, so the run's registry builds those kinds
    // through `own`, whose factories hold the new processes.
    let own = Arc::new(own);
    let mut registry = base_registry;
    let kinds: Vec<String> = own.kinds().map(str::to_owned).collect();
    for kind in kinds {
        let Some(descriptor) = own.descriptor(&kind) else { continue };
        let own = own.clone();
        registry.register_described(descriptor, move |doc| own.build(doc));
    }
    let live = snapshot.live.as_ref().map(|live| live.beside(host.revoker()));
    Ok(Some(RunPlugins { registry, tools, live }))
}

/// `prepared` with the run's values; `None` when nothing changes.
fn with_values(
    prepared: &LoadedManifest,
    requested: &[String],
    project: &BTreeMap<String, String>,
    defaults: &BTreeMap<String, String>,
) -> AppResult<Option<LoadedManifest>> {
    let name = prepared.manifest.name.clone();
    let mut manifest = prepared.clone();
    let Runtime::Process(process) = &mut manifest.manifest.runtime else {
        return Err(AppError::InvalidInput(format!(
            "plugin_env of graphrt.yaml: {name} is not a plugin that runs as a process"
        )));
    };
    let mut changed = false;
    for (variable, value) in project {
        if !requested.contains(variable) {
            let asked = if requested.is_empty() { "none".to_owned() } else { requested.join(", ") };
            return Err(AppError::InvalidInput(format!(
                "plugin_env of graphrt.yaml: the plugin {name} does not ask for {variable} (it asks for: {asked})"
            )));
        }
        changed |= process.env.insert(variable.clone(), value.clone()).as_ref() != Some(value);
    }
    for (variable, value) in defaults {
        if requested.contains(variable) && !process.env.contains_key(variable) {
            process.env.insert(variable.clone(), value.clone());
            changed = true;
        }
    }
    Ok(changed.then_some(manifest))
}

/// Endings of the folder settings of local-file plugins that list the folders read from
/// (`WHATSAPP_WEB_ALLOWED_FILE_DIRS`: the folders `send_file` may send from).
const INPUT_FOLDER_SUFFIXES: &[&str] = &["_ALLOWED_DIRS", "_INPUT_DIRS", "_ALLOWED_FILE_DIRS"];

/// Whether a setting name lists folders a plugin may read files from.
pub(crate) fn is_read_folder_setting(variable: &str) -> bool {
    INPUT_FOLDER_SUFFIXES.iter().any(|suffix| variable.ends_with(suffix))
}

/// Whether the plugin `name` reads files only from folders a setting of its own lists, by what
/// it asks for: the loaded plugin's, else the catalog entry's. Such a plugin can be given the
/// agent's own folder for a run, and with it the files a person picks on the run form.
pub(crate) fn reads_from_listed_folders(name: &str) -> bool {
    let loaded = super::active::current()
        .and_then(|snapshot| snapshot.plugin(name).map(|plugin| plugin.permissions.env.clone()));
    let asked = loaded.or_else(|| {
        let catalog = super::active::current_catalog()?;
        catalog.plugins.iter().find(|entry| entry.name == name).map(|entry| entry.permissions.env.clone())
    });
    asked.is_some_and(|variables| variables.iter().any(|variable| is_read_folder_setting(variable)))
}
/// Ending of the folder setting that local-file plugins save their files to.
const OUTPUT_FOLDER_SUFFIX: &str = "_OUTPUT_DIR";

/// For an agent whose folder is `root`: every folder setting of the loaded `plugins` that
/// lists where files are read from gets `root`, the one files are saved to gets `output`,
/// unless the person set it (then it is left out). Applied as [`RunPluginEnv::defaults`].
pub(crate) fn folder_defaults(plugins: &[&str], root: &Path, output: &Path) -> PluginEnv {
    let Some(snapshot) = super::active::current() else { return PluginEnv::new() };
    folder_defaults_of(&snapshot, plugins, root, output)
}

pub(super) fn folder_defaults_of(snapshot: &PluginSnapshot, plugins: &[&str], root: &Path, output: &Path) -> PluginEnv {
    let mut env = PluginEnv::new();
    for name in plugins {
        let Some(plugin) = snapshot.plugin(name) else { continue };
        // A setting the person stored (already in the manifest the host runs) stays theirs.
        let is_set = |variable: &str| match snapshot.build.prepared.get(*name).map(|loaded| &loaded.manifest.runtime) {
            Some(Runtime::Process(process)) => process.env.contains_key(variable),
            _ => false,
        };
        let mut values = BTreeMap::new();
        for variable in plugin.permissions.env.iter().filter(|variable| !is_set(variable)) {
            if is_read_folder_setting(variable) {
                values.insert(variable.clone(), root.to_string_lossy().into_owned());
            } else if variable.ends_with(OUTPUT_FOLDER_SUFFIX) {
                values.insert(variable.clone(), output.to_string_lossy().into_owned());
            }
        }
        if !values.is_empty() {
            env.insert((*name).to_owned(), values);
        }
    }
    env
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;

    fn manifest(env: &[(&str, &str)]) -> LoadedManifest {
        let json = serde_json::json!({
            "name": "sheet-tool",
            "version": "1.0.0",
            "description": "test",
            "runtime": "process",
            "command": "node",
            "args": ["plugin.mjs"],
            "env": env.iter().map(|(k, v)| ((*k).to_owned(), serde_json::Value::from(*v))).collect::<serde_json::Map<_, _>>(),
            "permissions": { "network": false, "secrets": false, "env": [] },
            "nodes": []
        });
        let manifest = graphrt_plugin::PluginManifest::from_json(&json.to_string()).unwrap();
        LoadedManifest { manifest, dir: std::path::PathBuf::from("/plugins/sheet-tool") }
    }

    fn values(pairs: &[(&str, &str)]) -> BTreeMap<String, String> {
        pairs.iter().map(|(k, v)| ((*k).to_owned(), (*v).to_owned())).collect()
    }

    fn process_env(manifest: &LoadedManifest) -> BTreeMap<String, String> {
        match &manifest.manifest.runtime {
            Runtime::Process(process) => process.env.clone().into_iter().collect(),
            _ => BTreeMap::new(),
        }
    }

    const REQUESTED: [&str; 2] = ["SHEET_INPUT_DIRS", "SHEET_OUTPUT_DIR"];

    fn requested() -> Vec<String> {
        REQUESTED.iter().map(|name| (*name).to_owned()).collect()
    }

    #[test]
    fn project_values_win_and_defaults_fill_only_what_is_unset() {
        // The person set the output folder in the app (the keychain value is in the manifest).
        let prepared = manifest(&[("SHEET_OUTPUT_DIR", "/home/me/decks")]);
        let defaults = values(&[("SHEET_INPUT_DIRS", "/agent"), ("SHEET_OUTPUT_DIR", "/agent/reports")]);
        let with_defaults = with_values(&prepared, &requested(), &BTreeMap::new(), &defaults).unwrap().unwrap();
        assert_eq!(
            process_env(&with_defaults),
            values(&[("SHEET_INPUT_DIRS", "/agent"), ("SHEET_OUTPUT_DIR", "/home/me/decks")])
        );

        let project = values(&[("SHEET_OUTPUT_DIR", "/work/shop/out")]);
        let with_project = with_values(&prepared, &requested(), &project, &BTreeMap::new()).unwrap().unwrap();
        assert_eq!(process_env(&with_project)["SHEET_OUTPUT_DIR"], "/work/shop/out");
    }

    #[test]
    fn nothing_changes_when_every_value_is_already_there() {
        let prepared = manifest(&[("SHEET_INPUT_DIRS", "/data"), ("SHEET_OUTPUT_DIR", "/out")]);
        let defaults = values(&[("SHEET_INPUT_DIRS", "/agent")]);
        assert!(with_values(&prepared, &requested(), &BTreeMap::new(), &defaults).unwrap().is_none());
        let same = values(&[("SHEET_OUTPUT_DIR", "/out")]);
        assert!(with_values(&prepared, &requested(), &same, &BTreeMap::new()).unwrap().is_none());
    }

    #[test]
    fn a_project_variable_the_plugin_does_not_ask_for_is_refused_and_unasked_defaults_are_skipped() {
        let prepared = manifest(&[]);
        let typo = values(&[("SHEET_INPUT_DIR", "/data")]);
        let error = with_values(&prepared, &requested(), &typo, &BTreeMap::new()).unwrap_err().to_string();
        assert!(error.contains("does not ask for SHEET_INPUT_DIR"), "{error}");
        assert!(error.contains("SHEET_INPUT_DIRS, SHEET_OUTPUT_DIR"), "{error}");
        let unasked = values(&[("OTHER_ALLOWED_DIRS", "/agent")]);
        assert!(with_values(&prepared, &requested(), &BTreeMap::new(), &unasked).unwrap().is_none());
    }

    #[test]
    fn an_empty_run_env_is_empty() {
        let mut env = RunPluginEnv::default();
        assert!(env.is_empty());
        env.project.insert("duckdb".into(), BTreeMap::new());
        assert!(env.is_empty());
        env.defaults.insert("duckdb".into(), values(&[("DUCKDB_ALLOWED_DIRS", "/agent")]));
        assert!(!env.is_empty());
    }
}
