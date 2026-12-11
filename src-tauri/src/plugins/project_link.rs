//! Plugins of an imported project, run from the project folder itself.
//!
//! A sideloaded plugin is copied into the app's plugins folder, which breaks a project plugin
//! that reaches the rest of its project: `uv run --project ../..`, or an `environment` whose
//! lockfile and sources sit above the plugin folder (graphrt#239). So a project plugin is
//! *linked*: `<plugins>/<name>/graphrt-project-link.json` names the project's plugin folder,
//! and the plugin is loaded from there.
//!
//! What runs stays what the person approved: when they confirm the import (or "Reload from
//! folder"), the app hashes every file of the plugin folder and keeps those SHA-256 sums in the
//! link. They become the manifest's `checksums`, which graphrt checks before every process
//! start, so a changed plugin file stops the plugin with a message saying to reload, instead of
//! running code nobody approved. Caches (`__pycache__`, `*.pyc`) and hidden folders are not
//! hashed. Code outside the plugin folder (the project's `src` a plugin imports) is not covered;
//! `docs/import-project.md` says so.
//!
//! Like every sideloaded plugin, a project plugin starts untrusted (no settings or secrets),
//! is never auto-updated and is never matched against the catalog.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use graphrt_plugin::{LoadedManifest, Runtime};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

use super::install::{self, StagedPlugin, StagingDir};
use super::models::{InstallRecord, InstalledPlugin, PluginEvent, PluginSource};
use super::{settings, PluginService};
use crate::error::{AppError, AppResult};

/// The link file in `<plugins>/<name>/`.
pub(super) const LINK_FILE: &str = "graphrt-project-link.json";
/// Most files hashed in one plugin folder.
const MAX_FILES: usize = 5_000;
/// Most bytes hashed in one plugin folder.
const MAX_BYTES: u64 = 500 * 1024 * 1024;
/// Folder names never hashed (caches the plugin itself writes while it runs).
const SKIPPED_FOLDERS: &[&str] = &["__pycache__", "node_modules"];

/// What a link file holds.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct ProjectLink {
    /// The plugin folder in the project (absolute).
    pub folder: PathBuf,
    /// SHA-256 of every file the person approved, by path relative to `folder`.
    pub checksums: BTreeMap<String, String>,
    /// SHA-256 of the code the plugin runs from outside its folder (its `environment`'s
    /// lockfile and `pyproject.toml`, and every file under `python_path`), by path relative to
    /// `folder` (`../../uv.lock`, `../../src/shop/report.py`). graphrt pins only files inside
    /// the plugin folder, so the app checks these itself, when plugins load and before every run.
    #[serde(default)]
    pub outside: BTreeMap<String, String>,
}

impl ProjectLink {
    /// Approves `folder` as its files are now.
    ///
    /// # Errors
    /// As [`hash_folder`]; a manifest that cannot be read.
    pub(crate) fn approve(folder: PathBuf) -> AppResult<Self> {
        let manifest = LoadedManifest::from_dir(&folder).map_err(|error| {
            AppError::InvalidInput(format!("{} is not a graphrt plugin: {error}", folder.display()))
        })?;
        Ok(Self { checksums: hash_folder(&folder)?, outside: hash_outside(&manifest)?, folder })
    }

    /// The first file that differs from what was approved (changed, added or removed), inside
    /// the plugin folder or outside it.
    pub(crate) fn first_change(&self) -> Option<String> {
        if let Some(changed) = changed_file(&self.folder, &self.checksums) {
            return Some(changed);
        }
        let manifest = match LoadedManifest::from_dir(&self.folder) {
            Ok(manifest) => manifest,
            Err(error) => return Some(error.to_string()),
        };
        match hash_outside(&manifest) {
            Ok(current) => {
                let changed =
                    self.outside.iter().find(|(path, sum)| current.get(*path) != Some(*sum)).map(|(path, _)| path);
                let added = current.keys().find(|path| !self.outside.contains_key(*path));
                changed.or(added).map(|path| display_outside(path))
            }
            Err(error) => Some(error.to_string()),
        }
    }
}

/// `../../src/shop/report.py` as people read it: `src/shop/report.py` (outside the plugin folder).
fn display_outside(path: &str) -> String {
    path.trim_start_matches("../").to_owned()
}

/// The files outside the plugin folder its `environment` runs: the lockfile (with the
/// `pyproject.toml` beside a `uv.lock`) and everything under `python_path`. Files inside the
/// plugin folder are left to [`hash_folder`].
///
/// # Errors
/// As [`hash_folder`].
fn hash_outside(manifest: &LoadedManifest) -> AppResult<BTreeMap<String, String>> {
    let mut sums = BTreeMap::new();
    let Runtime::Process(process) = &manifest.manifest.runtime else { return Ok(sums) };
    let Some(environment) = &process.environment else { return Ok(sums) };
    let folder = &manifest.dir;
    let mut entries: Vec<String> = Vec::new();
    if let Some(lockfile) = &environment.lockfile {
        entries.push(lockfile.clone());
        if Path::new(lockfile).file_name().is_some_and(|name| name == "uv.lock") {
            let pyproject = Path::new(lockfile).with_file_name("pyproject.toml");
            entries.push(pyproject.to_string_lossy().replace('\\', "/"));
        }
    }
    entries.extend(environment.python_path.iter().cloned());
    for entry in entries {
        let path = folder.join(&entry);
        // Inside the plugin folder: already pinned.
        if !entry.starts_with("..") {
            continue;
        }
        if path.is_dir() {
            for (relative, sum) in hash_folder(&path)? {
                sums.insert(format!("{}/{relative}", entry.trim_end_matches('/')), sum);
            }
        } else if path.is_file() {
            sums.insert(entry.clone(), sha256_file(&path)?);
        }
    }
    Ok(sums)
}

/// The link of an installed plugin folder, `None` for an ordinary (copied) plugin.
///
/// # Errors
/// A message when the link file is there but cannot be read.
pub(crate) fn read_link(dir: &Path) -> Result<Option<ProjectLink>, String> {
    let path = dir.join(LINK_FILE);
    if !path.is_file() {
        return Ok(None);
    }
    let text = std::fs::read_to_string(&path).map_err(|error| format!("cannot read {}: {error}", path.display()))?;
    serde_json::from_str(&text).map(Some).map_err(|error| format!("{} is damaged: {error}", path.display()))
}

/// The linked plugin's manifest, loaded from its project folder with the approved checksums.
///
/// # Errors
/// A message in plain words: the folder is gone, it is no plugin any more, or a file changed
/// since it was approved.
pub(super) fn load_linked(link: &ProjectLink) -> Result<LoadedManifest, String> {
    let folder = link.folder.display();
    if !link.folder.is_dir() {
        return Err(format!("its project folder {folder} is not on this computer any more"));
    }
    let mut manifest = LoadedManifest::from_dir(&link.folder)
        .map_err(|error| format!("the plugin in {folder} cannot be read: {error}"))?;
    let name = manifest.manifest.name.clone();
    if let Some(changed) = link.first_change() {
        return Err(format!(
            "{changed} of plugin {name} changed since you approved it: open the agent and choose Reload from folder"
        ));
    }
    manifest.manifest.checksums = link.checksums.iter().map(|(path, sum)| (path.clone(), sum.clone())).collect();
    resolve_command(&mut manifest)?;
    Ok(manifest)
}

/// The first file that differs from what was approved (changed, added or removed).
fn changed_file(folder: &Path, approved: &BTreeMap<String, String>) -> Option<String> {
    match hash_folder(folder) {
        Ok(current) => {
            let changed = approved.iter().find(|(path, sum)| current.get(*path) != Some(*sum)).map(|(path, _)| path);
            let added = current.keys().find(|path| !approved.contains_key(*path));
            changed.or(added).cloned()
        }
        Err(error) => Some(error.to_string()),
    }
}

/// A bare `command` other than `node` (which the app supplies), resolved to a full path: an app
/// started from the desktop often has a shorter `PATH` than a terminal (`~/.local/bin`, Homebrew).
fn resolve_command(manifest: &mut LoadedManifest) -> Result<(), String> {
    let name = manifest.manifest.name.clone();
    let Runtime::Process(process) = &mut manifest.manifest.runtime else { return Ok(()) };
    let command = process.command.clone();
    // graphrt runs the Python it prepared for an `environment` instead of `command`.
    if process.environment.is_some() {
        return Ok(());
    }
    if command == super::host::NODE_COMMAND || Path::new(&command).components().count() > 1 {
        return Ok(());
    }
    match find_program(&command) {
        Some(path) => {
            process.command = path.to_string_lossy().into_owned();
            Ok(())
        }
        None => Err(format!(
            "plugin {name} runs `{command}`, which is not installed on this computer (or not where apps can find it)"
        )),
    }
}

/// `program` on the app's `PATH` or in the usual places people install tools.
fn find_program(program: &str) -> Option<PathBuf> {
    let mut folders: Vec<PathBuf> =
        std::env::var_os("PATH").map(|path| std::env::split_paths(&path).collect()).unwrap_or_default();
    if let Some(home) = std::env::var_os("HOME").map(PathBuf::from) {
        folders.extend([home.join(".local/bin"), home.join(".cargo/bin")]);
    }
    folders.extend(["/opt/homebrew/bin", "/usr/local/bin", "/usr/bin"].map(PathBuf::from));
    let names: Vec<String> = if cfg!(windows) {
        vec![format!("{program}.exe"), format!("{program}.cmd"), program.to_owned()]
    } else {
        vec![program.to_owned()]
    };
    folders.iter().flat_map(|folder| names.iter().map(move |name| folder.join(name))).find(|path| path.is_file())
}

/// SHA-256 of every file of `folder` by relative path (`/` separators), skipping hidden folders,
/// caches and links.
///
/// # Errors
/// `InvalidInput` for a folder with more than [`MAX_FILES`] files or [`MAX_BYTES`] bytes, or
/// an unreadable file.
pub(crate) fn hash_folder(folder: &Path) -> AppResult<BTreeMap<String, String>> {
    let mut sums = BTreeMap::new();
    let mut total: u64 = 0;
    let mut pending = vec![folder.to_path_buf()];
    while let Some(current) = pending.pop() {
        let entries = std::fs::read_dir(&current).map_err(|error| unreadable(&current, &error))?;
        for entry in entries {
            let entry = entry.map_err(|error| unreadable(&current, &error))?;
            let name = entry.file_name().to_string_lossy().into_owned();
            let kind = entry.file_type().map_err(|error| unreadable(&entry.path(), &error))?;
            if kind.is_dir() {
                if !name.starts_with('.') && !SKIPPED_FOLDERS.contains(&name.as_str()) {
                    pending.push(entry.path());
                }
                continue;
            }
            if !kind.is_file() || name.ends_with(".pyc") || name == ".DS_Store" {
                continue;
            }
            let path = entry.path();
            total = total.saturating_add(entry.metadata().map(|metadata| metadata.len()).unwrap_or(0));
            if sums.len() >= MAX_FILES || total > MAX_BYTES {
                return Err(AppError::InvalidInput(format!(
                    "the plugin folder {} is too large to approve (more than {MAX_FILES} files or 500 MB)",
                    folder.display()
                )));
            }
            sums.insert(relative(folder, &path), sha256_file(&path)?);
        }
    }
    Ok(sums)
}

fn relative(folder: &Path, path: &Path) -> String {
    path.strip_prefix(folder)
        .unwrap_or(path)
        .components()
        .map(|component| component.as_os_str().to_string_lossy().into_owned())
        .collect::<Vec<_>>()
        .join("/")
}

fn sha256_file(path: &Path) -> AppResult<String> {
    let bytes = std::fs::read(path).map_err(|error| unreadable(path, &error))?;
    Ok(Sha256::digest(&bytes).iter().map(|byte| format!("{byte:02x}")).collect())
}

fn unreadable(path: &Path, error: &std::io::Error) -> AppError {
    AppError::InvalidInput(format!("{} could not be read ({error})", path.display()))
}

/// Before a run: every project plugin `flow_yaml` uses still has the files the person approved,
/// outside its folder too (graphrt itself checks only the files inside it).
///
/// # Errors
/// `InvalidInput` naming the plugin and the changed file, and how to approve it again.
pub(crate) fn check_before_run(flow_yaml: &str) -> AppResult<()> {
    let Some(snapshot) = super::active::current() else { return Ok(()) };
    let Ok(workflow) = graphrt_core::Workflow::parse(flow_yaml) else { return Ok(()) };
    for node in &workflow.graph.nodes {
        let Some((plugin, _)) = node.kind.split_once('.') else { continue };
        let Some(link) = snapshot.plugin(plugin).and_then(|state| state.project_link.as_ref()) else { continue };
        if let Some(changed) = link.first_change() {
            return Err(AppError::InvalidInput(format!(
                "{changed} of plugin {plugin} changed since you approved it: open the agent, choose Reload from folder, \
                 then Approve and reload"
            )));
        }
    }
    Ok(())
}

impl PluginService {
    /// The project folders the installed linked plugins load from (GitHub copies holding one
    /// are never removed, see `projects::github_cleanup`).
    ///
    /// # Errors
    /// A link file that cannot be read: its folder is unknown, so the caller removes nothing.
    pub fn linked_project_folders(&self) -> AppResult<Vec<PathBuf>> {
        let mut folders = Vec::new();
        for dir in super::host::plugin_dirs(&self.plugins_dir) {
            if let Some(link) = read_link(&dir).map_err(AppError::Internal)? {
                folders.push(link.folder);
            }
        }
        Ok(folders)
    }

    /// Installs the plugin in `folder` (a project's plugin folder) as a link to that folder,
    /// approving its files as they are now (see the module docs). Linking it again approves the
    /// current files. Refused while a plugin of the same name is installed from the catalog.
    ///
    /// # Errors
    /// `InvalidInput` in plain words for a folder that is not a plugin, a plugin the app cannot
    /// load, a folder too large to hash; `Conflict` for a catalog plugin of the same name.
    pub async fn link_project_plugin(&self, folder: &Path) -> AppResult<InstalledPlugin> {
        let _change = self.changes.lock().await;
        let folder = std::fs::canonicalize(folder)
            .map_err(|_| AppError::InvalidInput(format!("the plugin folder {} is not there", folder.display())))?;
        let plugins_dir = self.plugins_dir.clone();
        if folder.starts_with(&plugins_dir) {
            return Err(AppError::InvalidInput("choose a project outside graphrt's own plugins folder".into()));
        }
        let manifest = LoadedManifest::from_dir(&folder).map_err(|error| {
            super::app_requirement::manifest_refusal(error.to_string(), |refusal| {
                format!("{} is not a graphrt plugin: {refusal}", folder.display())
            })
        })?;
        let name = manifest.manifest.name.clone();
        if !graphrt_plugin::is_valid_name(&name) {
            return Err(AppError::InvalidInput(format!("`{name}` is not a valid plugin name")));
        }
        let records = settings::install_records(&self.db)?;
        let installed = self.snapshot().plugin(&name).is_some() || plugins_dir.join(&name).exists();
        if installed && !records.get(&name).is_some_and(InstallRecord::is_local) {
            return Err(AppError::Conflict(format!(
                "a plugin called {name} is already installed from the catalog; remove it on the Plugins page first, \
                 then import again"
            )));
        }
        let link_folder = folder.clone();
        let link_name = name.clone();
        let installed_manifest = tokio::task::spawn_blocking(move || -> AppResult<LoadedManifest> {
            let link = ProjectLink::approve(link_folder)?;
            let staging = StagingDir::create(&plugins_dir)?;
            let dir = staging.path.join(&link_name);
            std::fs::create_dir_all(&dir).map_err(|error| unreadable(&dir, &error))?;
            std::fs::write(dir.join(LINK_FILE), serde_json::to_vec_pretty(&link)?)
                .map_err(|error| unreadable(&dir, &error))?;
            let base_registry = crate::flow::builtin_node_registry();
            let checks = install::InstallChecks {
                base_registry: &base_registry,
                permission_limit: None,
                expected_version: None,
            };
            install::finish_install(StagedPlugin { staging, dir, name: link_name }, &plugins_dir, &checks)
        })
        .await
        .map_err(|error| AppError::Internal(format!("the install task stopped: {error}")))??;
        settings::set_trusted(&self.db, &name, false)?;
        let record = InstallRecord {
            version: installed_manifest.manifest.version.clone(),
            source: PluginSource::Local,
            local_path: Some(folder.display().to_string()),
            ..InstallRecord::default()
        };
        settings::save_install_record(&self.db, &name, Some(record))?;
        log::info!("linked plugin {name} {} from a project folder", installed_manifest.manifest.version);
        self.reload();
        self.enforce_yanks_locked(None);
        self.events.send(PluginEvent::PluginsChanged);
        self.installed(&name)
    }

    /// Whether the installed plugin `name` is linked to `folder` with its current files approved.
    pub(crate) fn project_plugin_is_current(&self, name: &str, folder: &Path) -> bool {
        let Ok(Some(link)) = read_link(&self.plugins_dir.join(name)) else { return false };
        let same_folder = std::fs::canonicalize(folder).is_ok_and(|folder| folder == link.folder);
        same_folder && link.first_change().is_none()
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;

    #[test]
    fn hashes_every_file_but_caches_and_hidden_folders() {
        let folder = tempfile::tempdir().unwrap();
        let root = folder.path();
        std::fs::write(root.join("plugin.py"), "print('hi')\n").unwrap();
        std::fs::create_dir_all(root.join("lib/__pycache__")).unwrap();
        std::fs::create_dir_all(root.join(".venv")).unwrap();
        std::fs::write(root.join("lib/helpers.py"), "X = 1\n").unwrap();
        std::fs::write(root.join("lib/__pycache__/helpers.cpython-312.pyc"), "cache").unwrap();
        std::fs::write(root.join("lib/old.pyc"), "cache").unwrap();
        std::fs::write(root.join(".venv/x"), "env").unwrap();
        let sums = hash_folder(root).unwrap();
        assert_eq!(sums.keys().collect::<Vec<_>>(), ["lib/helpers.py", "plugin.py"]);
        assert_eq!(sums["lib/helpers.py"].len(), 64);
        assert_eq!(changed_file(root, &sums), None);
        // A cache the plugin writes while it runs is no change.
        std::fs::write(root.join("lib/__pycache__/plugin.cpython-312.pyc"), "new cache").unwrap();
        assert_eq!(changed_file(root, &sums), None);
        std::fs::write(root.join("lib/helpers.py"), "X = 2\n").unwrap();
        assert_eq!(changed_file(root, &sums).as_deref(), Some("lib/helpers.py"));
        std::fs::write(root.join("lib/helpers.py"), "X = 1\n").unwrap();
        std::fs::write(root.join("extra.py"), "").unwrap();
        assert_eq!(changed_file(root, &sums).as_deref(), Some("extra.py"));
    }

    #[cfg(unix)]
    #[test]
    fn a_bare_command_is_found_on_path_or_named_as_missing() {
        assert!(find_program("sh").is_some_and(|path| path.is_absolute()));
        assert_eq!(find_program("graphrt-no-such-program"), None);
    }
}
