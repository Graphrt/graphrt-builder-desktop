//! Short-lived working folders (the agent file for a deploy, a knowledge bundle, an unpacked
//! skill, a local model's working folder).
//!
//! They normally live in the system temporary folder (`TMPDIR`, else `/tmp`). A server
//! install often runs the app as a service user that cannot write there (systemd
//! `PrivateTmp` / `ProtectSystem`, a read-only container root without a tmpfs, wrong owner),
//! and a deploy then failed with a bare "Permission denied". When the system folder
//! refuses, the folder is made under the app's own data folder instead, which the app must
//! be able to write anyway.

use std::io;
use std::path::{Path, PathBuf};
use std::sync::OnceLock;

use crate::error::AppError;

const FALLBACK_DIR_NAME: &str = "scratch";

static FALLBACK_ROOT: OnceLock<PathBuf> = OnceLock::new();

/// Sets the app data folder the fallback is made in. Called once at startup; later calls
/// are ignored.
pub fn set_app_data_dir(app_data_dir: &Path) {
    let _ = FALLBACK_ROOT.set(app_data_dir.join(FALLBACK_DIR_NAME));
}

fn fallback_root() -> Option<&'static Path> {
    FALLBACK_ROOT.get().map(PathBuf::as_path)
}

/// A folder removed again when dropped, in the system temporary folder, else under the app
/// data folder. `prefix` names it for whoever looks at the disk.
///
/// # Errors
/// The error of the last folder tried, as [`WorkFolderError`], when none could be made.
pub fn work_folder(prefix: &str) -> Result<tempfile::TempDir, WorkFolderError> {
    work_folder_with(prefix, &std::env::temp_dir(), fallback_root())
}

fn work_folder_with(
    prefix: &str,
    system: &Path,
    fallback: Option<&Path>,
) -> Result<tempfile::TempDir, WorkFolderError> {
    let first = match make_in(prefix, system) {
        Ok(folder) => return Ok(folder),
        Err(error) => error,
    };
    let Some(fallback) = fallback else {
        return Err(WorkFolderError { tried: vec![(system.to_owned(), first)] });
    };
    match make_in(prefix, fallback) {
        Ok(folder) => {
            log::warn!(
                "the system temporary folder {} is not usable ({first}); working in {} instead",
                system.display(),
                fallback.display()
            );
            Ok(folder)
        }
        Err(second) => Err(WorkFolderError { tried: vec![(system.to_owned(), first), (fallback.to_owned(), second)] }),
    }
}

fn make_in(prefix: &str, root: &Path) -> io::Result<tempfile::TempDir> {
    std::fs::create_dir_all(root)?;
    tempfile::Builder::new().prefix(prefix).tempdir_in(root)
}

/// No working folder could be made; says which folders were tried and how to fix it.
#[derive(Debug)]
pub struct WorkFolderError {
    tried: Vec<(PathBuf, io::Error)>,
}

impl std::fmt::Display for WorkFolderError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "the app could not make a working folder. ")?;
        for (index, (folder, error)) in self.tried.iter().enumerate() {
            if index > 0 {
                write!(f, "; ")?;
            }
            write!(f, "{}: {error}", folder.display())?;
        }
        write!(
            f,
            ". Give the user that runs the app write access to one of these folders, or set TMPDIR to a folder it can write."
        )
    }
}

impl std::error::Error for WorkFolderError {}

impl From<WorkFolderError> for AppError {
    fn from(error: WorkFolderError) -> Self {
        AppError::Internal(error.to_string())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn uses_the_system_folder_when_it_works() {
        let system = tempfile::tempdir().unwrap();
        let folder = work_folder_with("t-", system.path(), None).unwrap();
        assert!(folder.path().starts_with(system.path()));
    }

    #[test]
    fn falls_back_when_the_system_folder_is_unusable() {
        let base = tempfile::tempdir().unwrap();
        let blocked = base.path().join("file");
        std::fs::write(&blocked, b"x").unwrap(); // a file: no folder can be made under it
        let fallback = base.path().join("scratch");
        let folder = work_folder_with("t-", &blocked.join("tmp"), Some(&fallback)).unwrap();
        assert!(folder.path().starts_with(&fallback));
        assert!(folder.path().is_dir());
    }

    #[test]
    fn the_error_names_every_folder_tried() {
        let base = tempfile::tempdir().unwrap();
        let blocked = base.path().join("file");
        std::fs::write(&blocked, b"x").unwrap();
        let (first, second) = (blocked.join("a"), blocked.join("b"));
        let error = work_folder_with("t-", &first, Some(&second)).unwrap_err().to_string();
        assert!(
            error.contains(&first.display().to_string()) && error.contains(&second.display().to_string()),
            "{error}"
        );
        assert!(error.contains("TMPDIR"), "{error}");
    }
}
