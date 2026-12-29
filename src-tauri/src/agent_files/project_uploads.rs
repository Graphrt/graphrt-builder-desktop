//! Moving the files a person gave an imported agent (`uploads/` of its own workspace) into the
//! project copy, so the workspace can become a link to the project folder
//! ([`super::AgentFiles::use_project_folder`]).
//!
//! A person's file is never lost or overwritten:
//! - Only plain files directly in a real `uploads/` folder are moved. A link (the folder or a
//!   file in it), a folder inside it or anything else stops the move before it starts.
//! - Every file keeps its name, so a `workspace:uploads/<name>` reference (a run's saved inputs,
//!   a chat attachment, a paused run's snapshot) names the same file once the workspace is the
//!   project folder.
//! - A file is first given a second name in the project's `uploads/` (a hard link, which never
//!   replaces a file of that name), and only removed from the workspace when every file has one.
//!   A name the project's `uploads/` already uses for another file stops the move.
//! - Whatever fails half way, every file is put back where it was, and a name made in the project
//!   copy is removed only while the workspace holds the same file.

use std::path::{Path, PathBuf};

use super::intake::UPLOADS_DIR;

/// The files moved out of a workspace's `uploads/` into the project's, by name.
#[derive(Debug)]
pub(super) struct MovedUploads {
    from: PathBuf,
    to: PathBuf,
    names: Vec<std::ffi::OsString>,
}

/// Moves every file of `workspace/uploads` to `project/uploads` and removes the then empty
/// `workspace/uploads`. `Err` says why nothing was moved (every file is where it was).
pub(super) fn move_uploads(workspace: &Path, project: &Path) -> Result<MovedUploads, String> {
    if !cfg!(unix) {
        return Err("this system has no links, so the workspace cannot be the project folder".into());
    }
    let from = workspace.join(UPLOADS_DIR);
    let to = project.join(UPLOADS_DIR);
    let kind = std::fs::symlink_metadata(&from).map_err(|error| format!("its uploads/ cannot be read: {error}"))?;
    if !kind.is_dir() {
        return Err("its uploads/ is a link or not a folder".into());
    }
    let names = plain_file_names(&from)?;
    let made_to = match std::fs::symlink_metadata(&to) {
        Ok(kind) if kind.is_dir() => false,
        Ok(_) => return Err("the project's uploads/ is a link or not a folder".into()),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
            std::fs::create_dir(&to).map_err(|error| format!("the project's uploads/ cannot be made: {error}"))?;
            true
        }
        Err(error) => return Err(format!("the project's uploads/ cannot be read: {error}")),
    };
    let mut moved = MovedUploads { from, to, names: Vec::with_capacity(names.len()) };
    for name in names {
        if let Err(why) = moved.give_project_name(&name) {
            moved.put_back();
            if made_to {
                let _ = std::fs::remove_dir(&moved.to);
            }
            return Err(why);
        }
        moved.names.push(name);
    }
    for name in &moved.names {
        if let Err(error) = std::fs::remove_file(moved.from.join(name)) {
            let why = format!("{} could not leave its uploads/: {error}", name.to_string_lossy());
            moved.put_back();
            return Err(why);
        }
    }
    if let Err(error) = std::fs::remove_dir(&moved.from) {
        moved.put_back();
        return Err(format!("its uploads/ could not be removed: {error}"));
    }
    Ok(moved)
}

/// The names in `folder`, each a plain file (not a link, not a folder).
fn plain_file_names(folder: &Path) -> Result<Vec<std::ffi::OsString>, String> {
    let entries = std::fs::read_dir(folder).map_err(|error| format!("its uploads/ cannot be read: {error}"))?;
    let mut names = Vec::new();
    for entry in entries {
        let entry = entry.map_err(|error| format!("its uploads/ cannot be read: {error}"))?;
        let kind = entry.file_type().map_err(|error| format!("its uploads/ cannot be read: {error}"))?;
        if !kind.is_file() {
            return Err(format!("uploads/{} is a link or a folder", entry.file_name().to_string_lossy()));
        }
        names.push(entry.file_name());
    }
    Ok(names)
}

impl MovedUploads {
    /// Gives the file `name` of the workspace the same name in the project's `uploads/`. A name
    /// that already is the same file (a move stopped before) is kept.
    fn give_project_name(&self, name: &std::ffi::OsStr) -> Result<(), String> {
        let (source, target) = (self.from.join(name), self.to.join(name));
        match std::fs::hard_link(&source, &target) {
            Ok(()) => Ok(()),
            Err(_) if same_file(&source, &target) => Ok(()),
            Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => {
                Err(format!("the project's uploads/ already has another file named {}", name.to_string_lossy()))
            }
            Err(error) => Err(format!("{} could not be moved to the project: {error}", name.to_string_lossy())),
        }
    }

    /// Puts every moved file back in the workspace's `uploads/`, then removes its name in the
    /// project copy, but only where the workspace holds the same file again. A step that fails
    /// is logged and leaves the file in the project copy, never nowhere.
    pub(super) fn put_back(&self) {
        if let Err(error) = std::fs::create_dir_all(&self.from) {
            log::error!("the files moved to {} could not be put back: {error}", self.to.display());
            return;
        }
        for name in &self.names {
            let (source, target) = (self.from.join(name), self.to.join(name));
            if std::fs::symlink_metadata(&source).is_err() {
                if let Err(error) = std::fs::hard_link(&target, &source) {
                    log::error!(
                        "{} stays in {}: it could not be put back: {error}",
                        name.to_string_lossy(),
                        self.to.display()
                    );
                    continue;
                }
            }
            if same_file(&source, &target) {
                if let Err(error) = std::fs::remove_file(&target) {
                    log::warn!("{} is in both folders: {error}", name.to_string_lossy());
                }
            }
        }
    }

    /// How many files were moved.
    pub(super) fn count(&self) -> usize {
        self.names.len()
    }
}

/// Whether `left` and `right` are one file (two names of it), neither a link.
#[cfg(unix)]
fn same_file(left: &Path, right: &Path) -> bool {
    use std::os::unix::fs::MetadataExt;
    match (std::fs::symlink_metadata(left), std::fs::symlink_metadata(right)) {
        (Ok(left), Ok(right)) => {
            left.is_file() && right.is_file() && left.dev() == right.dev() && left.ino() == right.ino()
        }
        _ => false,
    }
}

#[cfg(not(unix))]
fn same_file(_left: &Path, _right: &Path) -> bool {
    false
}

#[cfg(all(test, unix))]
mod tests {
    use std::os::unix::fs::PermissionsExt;
    use std::path::{Path, PathBuf};

    use super::super::AgentFiles;

    const AGENT: &str = "agent-1";

    /// An agent whose workspace holds `uploads/` with `given` files, and a project copy the app
    /// unpacked.
    struct Rig {
        home: tempfile::TempDir,
        files: AgentFiles,
        project: PathBuf,
        workspace: PathBuf,
    }

    fn rig(given: &[(&str, &str)]) -> Rig {
        let home = tempfile::tempdir().unwrap();
        let files = AgentFiles::new(&home.path().join("app-data"));
        let project = home.path().join("app-data/projects/uploaded/weekly-report");
        std::fs::create_dir_all(project.join("workflows")).unwrap();
        let project = std::fs::canonicalize(project).unwrap();
        let workspace = files.agent_dir(AGENT);
        std::fs::create_dir_all(workspace.join("uploads")).unwrap();
        for (name, text) in given {
            std::fs::write(workspace.join("uploads").join(name), text).unwrap();
        }
        Rig { home, files, project, workspace }
    }

    impl Rig {
        fn link(&self, runs_going: bool) -> bool {
            self.files.use_project_folder(AGENT, &self.project, runs_going).unwrap()
        }

        /// The workspace is still the agent's own folder, holding exactly `given` in `uploads/`.
        fn assert_untouched(&self, given: &[(&str, &str)]) {
            assert!(std::fs::read_link(&self.workspace).is_err(), "the workspace is not linked");
            assert_eq!(names_in(&self.workspace.join("uploads")).len(), given.len());
            for (name, text) in given {
                assert_eq!(std::fs::read_to_string(self.workspace.join("uploads").join(name)).unwrap(), *text);
            }
        }
    }

    fn names_in(folder: &Path) -> Vec<String> {
        let mut names: Vec<String> = std::fs::read_dir(folder)
            .map(|entries| entries.map(|entry| entry.unwrap().file_name().to_string_lossy().into_owned()).collect())
            .unwrap_or_default();
        names.sort();
        names
    }

    /// Whether this process ignores folder permissions (root): the tests that make a step fail
    /// with a read-only folder cannot run then.
    fn permissions_are_ignored(folder: &Path) -> bool {
        let probe = folder.join("probe");
        let ignored = std::fs::write(&probe, "x").is_ok();
        let _ = std::fs::remove_file(probe);
        if ignored {
            eprintln!("folder permissions are ignored here (root): skipped");
        }
        ignored
    }

    fn set_mode(folder: &Path, mode: u32) {
        std::fs::set_permissions(folder, std::fs::Permissions::from_mode(mode)).unwrap();
    }

    #[test]
    fn given_files_join_the_uploads_the_project_already_has() {
        let rig = rig(&[("brief.txt", "the brief")]);
        std::fs::create_dir_all(rig.project.join("uploads")).unwrap();
        std::fs::write(rig.project.join("uploads/plan.txt"), "the plan").unwrap();

        assert!(rig.link(false));

        assert_eq!(std::fs::canonicalize(&rig.workspace).unwrap(), rig.project);
        assert_eq!(names_in(&rig.project.join("uploads")), ["brief.txt", "plan.txt"]);
        assert_eq!(std::fs::read_to_string(rig.project.join("uploads/brief.txt")).unwrap(), "the brief");
        assert_eq!(std::fs::read_to_string(rig.project.join("uploads/plan.txt")).unwrap(), "the plan");
        // Asked again (the next run): the link holds, nothing moves.
        assert!(rig.link(false));
    }

    /// A name the project's `uploads/` already uses stops the whole move: the file moved before
    /// it is taken back, nothing is overwritten.
    #[test]
    fn a_name_the_project_already_uses_moves_nothing() {
        let given = [("a.txt", "mine a"), ("b.txt", "mine b"), ("c.txt", "mine c")];
        let rig = rig(&given);
        std::fs::create_dir_all(rig.project.join("uploads")).unwrap();
        std::fs::write(rig.project.join("uploads/b.txt"), "the project's b").unwrap();

        assert!(!rig.link(false));

        rig.assert_untouched(&given);
        assert_eq!(names_in(&rig.project.join("uploads")), ["b.txt"]);
        assert_eq!(std::fs::read_to_string(rig.project.join("uploads/b.txt")).unwrap(), "the project's b");
    }

    #[test]
    fn links_in_or_as_uploads_move_nothing() {
        // A file in uploads/ that is a link.
        let given = [("brief.txt", "the brief")];
        let rig = rig(&given);
        let elsewhere = rig.home.path().join("elsewhere.txt");
        std::fs::write(&elsewhere, "not the agent's").unwrap();
        std::os::unix::fs::symlink(&elsewhere, rig.workspace.join("uploads/linked.txt")).unwrap();
        assert!(!rig.link(false));
        assert!(std::fs::read_link(&rig.workspace).is_err());
        assert_eq!(names_in(&rig.workspace.join("uploads")), ["brief.txt", "linked.txt"]);
        assert!(!rig.project.join("uploads").exists());
        assert_eq!(std::fs::read_to_string(&elsewhere).unwrap(), "not the agent's");

        // uploads/ itself a link.
        let rig = rig_with_linked_uploads();
        assert!(!rig.link(false));
        assert!(std::fs::read_link(rig.workspace.join("uploads")).is_ok(), "the link stays");
        assert!(!rig.project.join("uploads").exists());
        assert_eq!(std::fs::read_to_string(rig.home.path().join("their-folder/x.txt")).unwrap(), "theirs");
    }

    fn rig_with_linked_uploads() -> Rig {
        let rig = rig(&[]);
        std::fs::remove_dir(rig.workspace.join("uploads")).unwrap();
        let theirs = rig.home.path().join("their-folder");
        std::fs::create_dir_all(&theirs).unwrap();
        std::fs::write(theirs.join("x.txt"), "theirs").unwrap();
        std::os::unix::fs::symlink(&theirs, rig.workspace.join("uploads")).unwrap();
        rig
    }

    #[test]
    fn a_folder_in_uploads_or_other_files_in_the_workspace_move_nothing() {
        let given = [("brief.txt", "the brief")];
        let rig = rig(&given);
        std::fs::create_dir_all(rig.workspace.join("uploads/older")).unwrap();
        assert!(!rig.link(false));
        assert!(rig.workspace.join("uploads/older").is_dir());
        assert!(!rig.project.join("uploads").exists());

        let rig = super::tests::rig(&given);
        std::fs::create_dir_all(rig.workspace.join("reports")).unwrap();
        std::fs::write(rig.workspace.join("reports/deck.pptx"), "made").unwrap();
        assert!(!rig.link(false));
        rig.assert_untouched(&given);
        assert!(rig.workspace.join("reports/deck.pptx").is_file());
        assert!(!rig.project.join("uploads").exists());
    }

    #[test]
    fn nothing_moves_while_a_run_of_the_agent_is_going() {
        let given = [("brief.txt", "the brief")];
        let rig = rig(&given);
        assert!(!rig.link(true));
        rig.assert_untouched(&given);
        assert!(!rig.project.join("uploads").exists());
        assert!(rig.link(false));
    }

    /// A move stopped after a file already had its second name in the project (the app was
    /// closed): asked again, it goes on.
    #[test]
    fn a_move_stopped_before_goes_on() {
        let rig = rig(&[("brief.txt", "the brief")]);
        std::fs::create_dir_all(rig.project.join("uploads")).unwrap();
        std::fs::hard_link(rig.workspace.join("uploads/brief.txt"), rig.project.join("uploads/brief.txt")).unwrap();

        assert!(rig.link(false));

        assert_eq!(names_in(&rig.project.join("uploads")), ["brief.txt"]);
        assert_eq!(std::fs::read_to_string(rig.workspace.join("uploads/brief.txt")).unwrap(), "the brief");
    }

    /// A step that fails after files left the workspace puts every one back: when its `uploads/`
    /// cannot be removed, and when the workspace itself cannot be replaced by the link.
    #[test]
    fn a_move_that_fails_half_way_puts_every_file_back() {
        let given = [("a.txt", "mine a"), ("b.txt", "mine b")];
        let rig = rig(&given);
        set_mode(&rig.workspace, 0o500);
        if permissions_are_ignored(&rig.workspace) {
            set_mode(&rig.workspace, 0o700);
            return;
        }
        assert!(!rig.link(false), "uploads/ cannot be removed");
        set_mode(&rig.workspace, 0o700);
        rig.assert_untouched(&given);
        assert!(names_in(&rig.project.join("uploads")).is_empty());

        let agent_files = rig.workspace.parent().unwrap().to_path_buf();
        set_mode(&agent_files, 0o500);
        let replaced = rig.files.use_project_folder(AGENT, &rig.project, false);
        set_mode(&agent_files, 0o700);
        assert!(replaced.is_err(), "the workspace cannot be replaced: {replaced:?}");
        rig.assert_untouched(&given);
        assert!(names_in(&rig.project.join("uploads")).is_empty());

        // With the folders writable again the next run moves them.
        assert!(rig.link(false));
        assert_eq!(names_in(&rig.project.join("uploads")), ["a.txt", "b.txt"]);
    }
}
