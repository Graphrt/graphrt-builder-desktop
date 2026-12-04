//! Removing GitHub copies (see [`super::github`]) that never became an agent: the person left
//! the Import wizard, Check could not read the copy, or they copied another repository.
//!
//! - [`discard_copy`]: the page gives back the project folder of a copy it no longer needs.
//! - [`sweep_orphans`]: at start-up, copies older than [`ORPHAN_AGE`] that nothing uses (an
//!   app closed in the middle of the wizard, a page that could not say so).
//!
//! A copy is "in use" when an imported agent's project folder or an installed project plugin's
//! folder is inside it; such a copy is never removed. Only folders directly under the copies
//! folder are ever removed, never anything else the page names.

use std::path::{Component, Path, PathBuf};
use std::time::{Duration, SystemTime};

use serde::Serialize;

use crate::error::AppResult;
use crate::plugins::PluginService;
use crate::storage::Database;

/// A copy left this long without becoming an agent is removed at start-up.
pub const ORPHAN_AGE: Duration = Duration::from_secs(24 * 60 * 60);

/// What [`discard_copy`] did.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum DiscardOutcome {
    Removed,
    /// An agent or an installed plugin reads from it: kept.
    InUse,
    /// Not inside the copies folder (or already gone): nothing done.
    NotACopy,
}

/// The folders the app reads projects from: every imported agent's project folder and every
/// installed project plugin's folder (canonical where they still exist).
///
/// # Errors
/// Storage errors, an unreadable plugin link (the caller then removes nothing).
pub fn folders_in_use(db: &Database, plugins: &PluginService) -> AppResult<Vec<PathBuf>> {
    let mut folders = Vec::new();
    for agent in db.list_agents()? {
        if let Some(record) = super::store::load(db, &agent.id)? {
            folders.push(record.folder);
        }
    }
    folders.extend(plugins.linked_project_folders()?);
    Ok(folders.into_iter().map(|folder| std::fs::canonicalize(&folder).unwrap_or(folder)).collect())
}

/// The copy (a folder directly under `projects_dir`) that holds `folder`, `None` for a folder
/// anywhere else.
pub fn copy_root_of(projects_dir: &Path, folder: &Path) -> Option<PathBuf> {
    let projects_dir = std::fs::canonicalize(projects_dir).ok()?;
    let folder = std::fs::canonicalize(folder).ok()?;
    let relative = folder.strip_prefix(&projects_dir).ok()?;
    match relative.components().next()? {
        Component::Normal(name) if !name.to_string_lossy().starts_with('.') => Some(projects_dir.join(name)),
        _ => None,
    }
}

fn is_in_use(copy: &Path, in_use: &[PathBuf]) -> bool {
    in_use.iter().any(|folder| folder.starts_with(copy))
}

/// Removes the copy holding `folder` unless something uses it.
pub fn discard_copy(projects_dir: &Path, folder: &Path, in_use: &[PathBuf]) -> DiscardOutcome {
    let Some(copy) = copy_root_of(projects_dir, folder) else { return DiscardOutcome::NotACopy };
    if is_in_use(&copy, in_use) {
        log::info!("github import: kept {} (an agent or plugin uses it)", copy.display());
        return DiscardOutcome::InUse;
    }
    match std::fs::remove_dir_all(&copy) {
        Ok(()) => {
            log::info!("github import: removed the unused copy {}", copy.display());
            DiscardOutcome::Removed
        }
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => DiscardOutcome::NotACopy,
        Err(error) => {
            log::warn!("github import: could not remove the unused copy {}: {error}", copy.display());
            DiscardOutcome::NotACopy
        }
    }
}

/// Removes the copies under `projects_dir` last changed before `cutoff` that nothing uses;
/// returns how many. Dot folders (`.no-hooks`) and files are left alone.
pub fn sweep_orphans(projects_dir: &Path, in_use: &[PathBuf], cutoff: SystemTime) -> usize {
    let Ok(projects_dir) = std::fs::canonicalize(projects_dir) else { return 0 };
    let Ok(entries) = std::fs::read_dir(&projects_dir) else { return 0 };
    let mut removed = 0;
    for entry in entries.filter_map(Result::ok) {
        if entry.file_name().to_string_lossy().starts_with('.') {
            continue;
        }
        // `file_type` does not follow a symbolic link: a link is never a copy.
        let Ok(file_type) = entry.file_type() else { continue };
        if !file_type.is_dir() {
            continue;
        }
        let copy = entry.path();
        let old = entry.metadata().and_then(|metadata| metadata.modified()).is_ok_and(|changed| changed < cutoff);
        if !old || is_in_use(&copy, in_use) {
            continue;
        }
        match std::fs::remove_dir_all(&copy) {
            Ok(()) => removed += 1,
            Err(error) => log::warn!("github import: could not remove the old copy {}: {error}", copy.display()),
        }
    }
    removed
}

/// Start-up: [`sweep_orphans`] with [`ORPHAN_AGE`]. Removes nothing when the agents or the
/// plugin links cannot be read.
pub fn sweep_at_startup(app_data_dir: &Path, db: &Database, plugins: &PluginService) {
    let folders: Vec<PathBuf> =
        super::github::PROJECT_COPY_DIRS.iter().map(|dir| app_data_dir.join(dir)).filter(|dir| dir.is_dir()).collect();
    if folders.is_empty() {
        return;
    }
    let in_use = match folders_in_use(db, plugins) {
        Ok(in_use) => in_use,
        Err(error) => {
            log::warn!("github import: old copies kept, the agents could not be read: {error}");
            return;
        }
    };
    let cutoff = SystemTime::now().checked_sub(ORPHAN_AGE).unwrap_or(SystemTime::UNIX_EPOCH);
    let removed: usize = folders.iter().map(|projects_dir| sweep_orphans(projects_dir, &in_use, cutoff)).sum();
    if removed > 0 {
        log::info!("github import: removed {removed} old copies no agent uses");
    }
}

/// [`discard_copy`] for the copies of every source (GitHub, uploaded zip) under `app_data_dir`.
pub fn discard_any_copy(app_data_dir: &Path, folder: &Path, in_use: &[PathBuf]) -> DiscardOutcome {
    for dir in super::github::PROJECT_COPY_DIRS {
        match discard_copy(&app_data_dir.join(dir), folder, in_use) {
            DiscardOutcome::NotACopy => {}
            decided => return decided,
        }
    }
    DiscardOutcome::NotACopy
}

#[cfg(test)]
mod tests {
    use super::*;

    fn copies() -> (tempfile::TempDir, PathBuf) {
        let root = tempfile::tempdir().expect("temp dir");
        let projects = root.path().join("projects/github");
        std::fs::create_dir_all(projects.join(".no-hooks")).expect("no-hooks");
        (root, projects)
    }

    fn make_copy(projects: &Path, name: &str) -> PathBuf {
        let copy = projects.join(name);
        std::fs::create_dir_all(copy.join("agents/report")).expect("copy");
        std::fs::write(copy.join("graphrt.yaml"), "name: x\n").expect("file");
        std::fs::canonicalize(copy).expect("canonical")
    }

    #[test]
    fn discarding_removes_the_whole_copy_even_from_a_folder_inside_it() {
        let (_root, projects) = copies();
        let copy = make_copy(&projects, "graphrt-shop-1");
        assert_eq!(discard_copy(&projects, &copy.join("agents/report"), &[]), DiscardOutcome::Removed);
        assert!(!copy.exists());
        assert!(projects.join(".no-hooks").exists());
    }

    #[test]
    fn a_copy_an_agent_or_plugin_reads_is_never_discarded() {
        let (_root, projects) = copies();
        let copy = make_copy(&projects, "graphrt-shop-1");
        let in_use = vec![copy.join("agents/report")];
        assert_eq!(discard_copy(&projects, &copy, &in_use), DiscardOutcome::InUse);
        assert!(copy.exists());
    }

    #[test]
    fn folders_outside_the_copies_folder_are_never_discarded() {
        let (root, projects) = copies();
        let elsewhere = root.path().join("my-project");
        std::fs::create_dir_all(&elsewhere).expect("dir");
        assert_eq!(discard_copy(&projects, &elsewhere, &[]), DiscardOutcome::NotACopy);
        assert!(elsewhere.exists());
        // The copies folder itself and its dot folders are not copies either.
        assert_eq!(discard_copy(&projects, &projects, &[]), DiscardOutcome::NotACopy);
        assert_eq!(discard_copy(&projects, &projects.join(".no-hooks"), &[]), DiscardOutcome::NotACopy);
        assert!(projects.join(".no-hooks").exists());
        // `..` out of the copies folder resolves elsewhere.
        assert_eq!(discard_copy(&projects, &projects.join("../../my-project"), &[]), DiscardOutcome::NotACopy);
        assert!(elsewhere.exists());
        assert_eq!(discard_copy(&projects, &projects.join("gone"), &[]), DiscardOutcome::NotACopy);
    }

    #[cfg(unix)]
    #[test]
    fn a_symbolic_link_out_of_the_copies_folder_is_not_followed() {
        let (root, projects) = copies();
        let elsewhere = root.path().join("my-project");
        std::fs::create_dir_all(&elsewhere).expect("dir");
        std::os::unix::fs::symlink(&elsewhere, projects.join("link")).expect("link");
        assert_eq!(discard_copy(&projects, &projects.join("link"), &[]), DiscardOutcome::NotACopy);
        assert_eq!(sweep_orphans(&projects, &[], SystemTime::now() + Duration::from_secs(3600)), 0);
        assert!(elsewhere.exists());
    }

    #[test]
    fn the_sweep_removes_old_unused_copies_only() {
        let (_root, projects) = copies();
        let unused = make_copy(&projects, "graphrt-shop-1");
        let agent = make_copy(&projects, "graphrt-shop-2");
        let plugin = make_copy(&projects, "graphrt-shop-3");
        std::fs::write(projects.join("stray-file"), "x").expect("file");
        let in_use = vec![agent.clone(), plugin.join("agents/report")];

        // Nothing is old yet.
        let an_hour_ago = SystemTime::now() - Duration::from_secs(3600);
        assert_eq!(sweep_orphans(&projects, &in_use, an_hour_ago), 0);
        assert!(unused.exists());

        let in_an_hour = SystemTime::now() + Duration::from_secs(3600);
        assert_eq!(sweep_orphans(&projects, &in_use, in_an_hour), 1);
        assert!(!unused.exists());
        assert!(agent.exists());
        assert!(plugin.exists());
        assert!(projects.join(".no-hooks").exists());
        assert!(projects.join("stray-file").exists());
    }

    #[test]
    fn the_sweep_of_a_missing_folder_does_nothing() {
        let root = tempfile::tempdir().expect("temp dir");
        assert_eq!(sweep_orphans(&root.path().join("nope"), &[], SystemTime::now()), 0);
    }
}
