//! Files and pictures for agents: what a person attaches in a chat, and the files an agent
//! makes and hands back.
//!
//! Off unless the agent's steps ask for it. An agent gets this only when its workflow uses
//! the `files`, `documents` or `image` tools, or looks at pictures (`vision`); see
//! [`abilities`]. An agent that does not costs one text scan of its workflow per run: no
//! folder is created, no tool is registered and no image code runs.
//!
//! Layout:
//! - [`AgentFiles`] (this file): one workspace per agent, kept in the app data folder.
//! - [`abilities`]: what an agent's workflow can do with files, read from its steps.
//! - `wiring`: the graphrt tools, file resolver and image gate of one run.
//! - `intake`: copying a file the person chose into the workspace, after checking it.
//! - [`cards`]: what the screens show about a file (name, size, kind).
//! - `delivery`: the small picture shown on a card, and saving a file to disk.
//! - [`run_files`]: the files a run made, for the Run result screen.
//! - [`cleanup`]: removing attachments that were never sent and leftovers of closed conversations.
//!
//! # What is kept apart
//! - Every agent has its own folder ([`AgentFiles::agent_workspace`]). Its name is a hash
//!   of the agent id, so no id can name a path.
//! - Inside a chatbot's folder every conversation has its own part
//!   ([`FileScope::conversation_id`]): one customer's files are out of reach in another
//!   customer's chat, whatever the model is talked into.
//! - graphrt's workspace refuses paths that leave the folder, links, hidden names, programs
//!   and scripts, and enforces the size limits ([`workspace_limits`]).
//!
//! # What the webview may do
//! The webview never names a path on this computer. Attaching opens the system file dialog
//! from Rust, and a dropped file is taken only when the window itself reported that drop
//! ([`AgentFiles::remember_dropped`]). Saving opens the system save dialog from Rust. What
//! the webview sends back is a file's `reference` (`workspace:...`), which is looked up
//! inside one agent's workspace and nowhere else.
//!
//! # What is shown
//! A card shows a name, a size and a kind. Only pictures graphrt-image can decode (PNG,
//! JPEG, GIF, WebP) get a preview, and that preview is a small copy encoded again here.
//! HTML, SVG, PDF and everything else is offered as a download and never rendered.

pub mod abilities;
pub mod cards;
pub mod cleanup;
mod delivery;
mod intake;
mod lenient;
mod project_uploads;
pub mod run_files;
#[cfg(test)]
mod tests;
mod wiring;

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::Mutex;

use graphrt_files::{Workspace, WorkspaceLimits};

pub use self::abilities::FileAbilities;
pub use self::cards::FileCard;
pub use self::delivery::FilePreview;
pub(crate) use self::intake::{clean_picture, read_host_file};
pub use self::intake::{AttachOutcome, AttachProblem, AttachedFile, PathOrigin};
pub(crate) use self::wiring::{built_in_tool_names, image_gate, FileAccess, FileWiring};
use crate::error::{AppError, AppResult};

/// Folder of the agents' workspaces inside the app data folder.
pub const AGENT_FILES_DIR_NAME: &str = "agent-files";
/// Folder of an agent's workspace that plugins save their files to (see `engine`).
pub const REPORTS_DIR: &str = "reports";
/// Largest file a person can attach.
pub const MAX_ATTACHMENT_BYTES: u64 = 25 * 1024 * 1024;
/// Most files attached to one message (graphrt takes at most 16 files per run).
pub const MAX_ATTACHMENTS_PER_MESSAGE: usize = 8;
/// Most file cards one message or one run shows.
pub const MAX_FILE_CARDS: usize = 12;
/// Most dropped paths remembered at once; older ones are forgotten first.
const MAX_REMEMBERED_DROPS: usize = 256;

/// What one agent (or one conversation of a chatbot) may keep.
pub fn workspace_limits() -> WorkspaceLimits {
    WorkspaceLimits {
        max_file_bytes: 32 * 1024 * 1024,
        max_total_bytes: 256 * 1024 * 1024,
        max_files: 2_000,
        read_only: false,
        allow_executables: false,
    }
}

/// Whose files a run works with.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FileScope {
    pub agent_id: String,
    /// A chatbot conversation: its files live in a part of the agent's workspace that
    /// other conversations cannot reach. `None` for runs of the agent.
    pub conversation_id: Option<String>,
}

impl FileScope {
    /// The files of an agent's own runs.
    pub fn agent(agent_id: &str) -> Self {
        Self { agent_id: agent_id.to_owned(), conversation_id: None }
    }

    /// The files of one conversation of a chatbot.
    pub fn conversation(agent_id: &str, conversation_id: &str) -> Self {
        Self { agent_id: agent_id.to_owned(), conversation_id: Some(conversation_id.to_owned()) }
    }
}

/// The agents' file workspaces. One per app, shared as `Arc<AgentFiles>`.
#[derive(Debug)]
pub struct AgentFiles {
    root: PathBuf,
    /// One workspace object per agent, so every run of an agent shares one quota count.
    workspaces: Mutex<HashMap<String, Workspace>>,
    /// Paths the window reported as dropped onto it, oldest first.
    dropped_paths: Mutex<Vec<PathBuf>>,
    /// Held while an agent's workspace becomes a project folder, so two runs starting at once
    /// do not both move its files ([`Self::use_project_folder`]).
    linking: Mutex<()>,
}

impl AgentFiles {
    /// Workspaces below `<app data>/agent-files`. Nothing is created until an agent needs it.
    pub fn new(app_data_dir: &Path) -> Self {
        Self {
            root: app_data_dir.join(AGENT_FILES_DIR_NAME),
            workspaces: Mutex::new(HashMap::new()),
            dropped_paths: Mutex::new(Vec::new()),
            linking: Mutex::new(()),
        }
    }

    /// The folder of `agent_id`: 32 hex characters of a hash, never the id itself.
    fn agent_dir(&self, agent_id: &str) -> PathBuf {
        self.root.join(cleanup::folder_name(agent_id))
    }

    /// The whole workspace of an agent (created on first use, readable by the owner only).
    ///
    /// # Errors
    /// `Internal` when the folder cannot be created.
    pub fn agent_workspace(&self, agent_id: &str) -> AppResult<Workspace> {
        let mut workspaces =
            self.workspaces.lock().map_err(|_| AppError::Internal("agent files table lock poisoned".into()))?;
        if let Some(workspace) = workspaces.get(agent_id) {
            return Ok(workspace.clone());
        }
        let workspace = Workspace::dir(self.agent_dir(agent_id), workspace_limits())
            .map_err(|error| AppError::Internal(format!("could not open the agent's files: {error}")))?;
        workspaces.insert(agent_id.to_owned(), workspace.clone());
        Ok(workspace)
    }

    /// The folder of an agent's workspace on this computer (created on first use), for
    /// plugins that read and write files there themselves. Canonical, so a path a plugin
    /// reports can be matched against it.
    ///
    /// # Errors
    /// `Internal` when the folder cannot be created.
    pub fn agent_folder(&self, agent_id: &str) -> AppResult<PathBuf> {
        self.agent_workspace(agent_id)?;
        std::fs::canonicalize(self.agent_dir(agent_id))
            .map_err(|error| AppError::Internal(format!("could not open the agent's files: {error}")))
    }

    /// Makes the project folder the workspace of an agent imported from a zip or a GitHub link,
    /// so the files a person gives its runs (`uploads/`) and the files its plugins save (`reports/`)
    /// sit next to the project's own files, where its plugins already read, and show up as the
    /// run's files. Only a copy the app itself unpacked (`projects/uploaded`, `projects/github`
    /// of the app data folder) is used this way, never a folder a person pointed at. The
    /// workspace is a link to the folder, so it holds across restarts and deleting the agent
    /// removes the link, not the project.
    ///
    /// A workspace that holds nothing but `uploads/` (a person gave a run a file before the
    /// workspace was linked) is linked too: its files move to `uploads/` of the project copy
    /// under the same names, so every `workspace:uploads/<name>` reference still names them
    /// (see `project_uploads` for how no file is lost or overwritten). Not while
    /// `runs_going` (a run of the agent is working with those files now).
    ///
    /// Returns whether the agent's workspace is the project folder now. `false` (nothing
    /// changed) for a folder the app did not unpack, an agent whose workspace holds other
    /// files or files that cannot be moved safely (logged as a warning naming the agent), or
    /// a system without links.
    ///
    /// # Errors
    /// `Internal` when the link cannot be made (moved files are put back first).
    pub fn use_project_folder(&self, agent_id: &str, project_folder: &Path, runs_going: bool) -> AppResult<bool> {
        let Some(app_data) = self.root.parent() else { return Ok(false) };
        let Ok(project) = std::fs::canonicalize(project_folder) else { return Ok(false) };
        let unpacked_here = crate::projects::github::PROJECT_COPY_DIRS.iter().any(|dir| {
            std::fs::canonicalize(app_data.join(dir))
                .is_ok_and(|copies| project.starts_with(&copies) && project != copies)
        });
        if !unpacked_here {
            return Ok(false);
        }
        let _linking = self.linking.lock().map_err(|_| AppError::Internal("agent files link lock poisoned".into()))?;
        let workspace = self.agent_dir(agent_id);
        if let Ok(target) = std::fs::read_link(&workspace) {
            return Ok(std::fs::canonicalize(target).is_ok_and(|target| target == project));
        }
        let mut moved = None;
        if workspace.exists() {
            let names: Vec<std::ffi::OsString> = match std::fs::read_dir(&workspace) {
                Ok(entries) => entries.filter_map(|entry| entry.ok().map(|entry| entry.file_name())).collect(),
                Err(error) => {
                    log::warn!("agent {agent_id}: its files stay apart from its project folder: {error}");
                    return Ok(false);
                }
            };
            if names.iter().any(|name| name != self::intake::UPLOADS_DIR) {
                log::warn!(
                    "agent {agent_id}: its files stay apart from its project folder: its workspace holds more \
                     than uploads/, so plugins that read the project folder get no folder"
                );
                return Ok(false);
            }
            if !names.is_empty() {
                if runs_going {
                    log::warn!(
                        "agent {agent_id}: its files stay apart from its project folder while a run of it is going"
                    );
                    return Ok(false);
                }
                match project_uploads::move_uploads(&workspace, &project) {
                    Ok(files) => {
                        log::info!("agent {agent_id}: {} given file(s) moved to its project folder", files.count());
                        moved = Some(files);
                    }
                    Err(why) => {
                        log::warn!("agent {agent_id}: its files stay apart from its project folder: {why}");
                        return Ok(false);
                    }
                }
            }
            // Only a workspace nothing is left in can be replaced.
            if let Err(error) = std::fs::remove_dir(&workspace) {
                if let Some(moved) = &moved {
                    moved.put_back();
                }
                return Err(AppError::Internal(format!("could not replace the agent's empty folder: {error}")));
            }
        }
        if let Err(error) = link_folder(&project, &workspace) {
            if let Some(moved) = &moved {
                moved.put_back();
            }
            return Err(error);
        }
        if let Ok(mut workspaces) = self.workspaces.lock() {
            workspaces.remove(agent_id);
        }
        Ok(true)
    }

    /// [`Self::agent_folder`] of an agent that has a workspace, without creating one.
    fn existing_agent_folder(&self, agent_id: &str) -> Option<PathBuf> {
        std::fs::canonicalize(self.agent_dir(agent_id)).ok().filter(|folder| folder.is_dir())
    }

    /// The workspace of an agent that has one; `None` when the agent never kept a file.
    /// Unlike [`Self::agent_workspace`] this creates nothing, so looking a file up for an
    /// agent without files leaves no folder behind.
    ///
    /// # Errors
    /// As [`Self::agent_workspace`].
    pub fn existing_agent_workspace(&self, agent_id: &str) -> AppResult<Option<Workspace>> {
        if !self.agent_dir(agent_id).is_dir() {
            return Ok(None);
        }
        self.agent_workspace(agent_id).map(Some)
    }

    /// The part of an agent's workspace that `scope` may use.
    ///
    /// # Errors
    /// As [`Self::agent_workspace`].
    pub fn view(&self, scope: &FileScope) -> AppResult<Workspace> {
        let workspace = self.agent_workspace(&scope.agent_id)?;
        Ok(match &scope.conversation_id {
            Some(conversation_id) => workspace.scoped(conversation_id),
            None => workspace,
        })
    }

    /// Removes everything an agent kept (the agent was deleted). A folder that was never
    /// created is not an error.
    ///
    /// # Errors
    /// `Internal` when the folder exists and cannot be removed.
    pub fn forget_agent(&self, agent_id: &str) -> AppResult<()> {
        if let Ok(mut workspaces) = self.workspaces.lock() {
            workspaces.remove(agent_id);
        }
        match std::fs::remove_dir_all(self.agent_dir(agent_id)) {
            Ok(()) => Ok(()),
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(()),
            Err(error) => Err(AppError::Internal(format!("could not remove the agent's files: {error}"))),
        }
    }

    /// Records paths the window reported as dropped onto it. Only these can be attached
    /// by path ([`PathOrigin::Dropped`]); each is used once.
    pub fn remember_dropped(&self, paths: &[PathBuf]) {
        let Ok(mut dropped_paths) = self.dropped_paths.lock() else { return };
        for path in paths {
            if !dropped_paths.contains(path) {
                dropped_paths.push(path.clone());
            }
        }
        let excess = dropped_paths.len().saturating_sub(MAX_REMEMBERED_DROPS);
        dropped_paths.drain(..excess);
    }

    /// Whether `path` was dropped onto the window; forgets it, so it attaches once.
    fn take_dropped(&self, path: &Path) -> bool {
        let Ok(mut dropped_paths) = self.dropped_paths.lock() else { return false };
        match dropped_paths.iter().position(|dropped| dropped == path) {
            Some(index) => {
                dropped_paths.remove(index);
                true
            }
            None => false,
        }
    }
}

#[cfg(unix)]
fn link_folder(target: &Path, link: &Path) -> AppResult<()> {
    if let Some(parent) = link.parent() {
        std::fs::create_dir_all(parent)
            .map_err(|error| AppError::Internal(format!("could not create the agent files folder: {error}")))?;
    }
    std::os::unix::fs::symlink(target, link)
        .map_err(|error| AppError::Internal(format!("could not link the project folder as the agent's files: {error}")))
}

/// No links on this system: the agent keeps its own workspace.
#[cfg(not(unix))]
fn link_folder(_target: &Path, _link: &Path) -> AppResult<()> {
    Ok(())
}
