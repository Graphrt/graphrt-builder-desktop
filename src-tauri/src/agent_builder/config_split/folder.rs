//! Reads and writes the files of a project folder: the only part of the module that touches the
//! disk. Every path passes [`super::paths::check`], and no part of it, below the folder, may be
//! a symbolic link, so a link someone put in the folder cannot send a read or a write elsewhere.

use std::collections::BTreeMap;
use std::fs;
use std::io::Write as _;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

use super::paths::{self, PathProblem};
use super::{FileKind, Limits, LIMITS};

/// Why the folder could not be read or written.
#[derive(Debug, thiserror::Error)]
pub enum FolderError {
    #[error("the project folder {0} is not there")]
    NoFolder(String),
    #[error("`{path}` cannot be used: {problem}")]
    Unsafe { path: String, problem: PathProblem },
    #[error("`{0}` is, or sits below, a link; the project does not follow links")]
    Link(String),
    #[error("`{0}` is not a file the project can read")]
    NotAFile(String),
    #[error("`{path}` is {bytes} bytes, more than the {max} bytes allowed")]
    TooLarge { path: String, bytes: u64, max: usize },
    #[error("`{0}` is not text")]
    NotText(String),
    #[error("`{path}`: {source}")]
    Io { path: String, source: std::io::Error },
}

fn io(path: &str) -> impl FnOnce(std::io::Error) -> FolderError + '_ {
    move |source| FolderError::Io { path: path.to_owned(), source }
}

fn kind_of(path: &str) -> FileKind {
    if path.ends_with(".sql") {
        FileKind::Sql
    } else {
        FileKind::Rule
    }
}

/// The folder as a real directory, or an error.
fn root_of(root: &Path) -> Result<PathBuf, FolderError> {
    fs::canonicalize(root)
        .ok()
        .filter(|resolved| resolved.is_dir())
        .ok_or_else(|| FolderError::NoFolder(root.display().to_string()))
}

/// The absolute path of `path` below `root`, refusing a link on any part that exists.
fn below(root: &Path, path: &str) -> Result<PathBuf, FolderError> {
    paths::check(path).map_err(|problem| FolderError::Unsafe { path: path.to_owned(), problem })?;
    let mut current = root.to_path_buf();
    for part in path.split('/') {
        current.push(part);
        match fs::symlink_metadata(&current) {
            Ok(metadata) if metadata.file_type().is_symlink() => return Err(FolderError::Link(path.to_owned())),
            Ok(_) | Err(_) => {}
        }
    }
    Ok(current)
}

/// Reads the files `wanted` (project paths) from `root`. A missing file is left out of the
/// result (the join then says which one is missing); a link, a directory, a file over the
/// limits or one that is not UTF-8 text is an error.
///
/// # Errors
/// [`FolderError`].
pub fn read_files(root: &Path, wanted: &[String]) -> Result<BTreeMap<String, String>, FolderError> {
    read_files_with_limits(root, wanted, &LIMITS)
}

pub(crate) fn read_files_with_limits(
    root: &Path,
    wanted: &[String],
    limits: &Limits,
) -> Result<BTreeMap<String, String>, FolderError> {
    let root = root_of(root)?;
    let mut found = BTreeMap::new();
    let mut total: u64 = 0;
    for path in wanted {
        let full = below(&root, path)?;
        let metadata = match fs::symlink_metadata(&full) {
            Ok(metadata) => metadata,
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => continue,
            Err(error) => return Err(io(path)(error)),
        };
        if !metadata.is_file() {
            return Err(FolderError::NotAFile(path.clone()));
        }
        let max = kind_of(path).max_bytes(limits);
        if metadata.len() > max as u64 {
            return Err(FolderError::TooLarge { path: path.clone(), bytes: metadata.len(), max });
        }
        total += metadata.len();
        if total > limits.total_bytes as u64 {
            return Err(FolderError::TooLarge { path: path.clone(), bytes: total, max: limits.total_bytes });
        }
        let bytes = fs::read(&full).map_err(io(path))?;
        let text = String::from_utf8(bytes).map_err(|_| FolderError::NotText(path.clone()))?;
        found.insert(path.clone(), text);
    }
    Ok(found)
}

static STAGE_COUNTER: AtomicU64 = AtomicU64::new(0);

/// Writes `files` below `root` and removes the `stale` files (earlier files of the project that
/// the new version no longer has).
///
/// All-or-nothing as far as a disk allows: every path is checked, every file is written to a
/// temporary name next to its place first, and only when all of them are written are they
/// renamed into place. A failure before that leaves the folder as it was and removes what was
/// staged. Folders are made as needed; nothing outside `files` and `stale` is touched.
///
/// # Errors
/// [`FolderError`].
pub fn write_files(root: &Path, files: &BTreeMap<String, String>, stale: &[String]) -> Result<(), FolderError> {
    let root = root_of(root)?;
    // Everything is checked before the first byte is written.
    let mut targets = Vec::with_capacity(files.len());
    for path in files.keys() {
        targets.push((path, below(&root, path)?));
    }
    let mut removals = Vec::new();
    for path in stale.iter().filter(|path| !files.contains_key(*path)) {
        removals.push(below(&root, path)?);
    }
    let mut staged: Vec<(PathBuf, PathBuf)> = Vec::with_capacity(targets.len());
    let mut stage = || -> Result<(), FolderError> {
        for (path, target) in &targets {
            if let Some(parent) = target.parent() {
                make_folders(&root, parent, path)?;
            }
            if fs::symlink_metadata(target).is_ok_and(|metadata| !metadata.is_file()) {
                return Err(FolderError::NotAFile((*path).clone()));
            }
            let number = STAGE_COUNTER.fetch_add(1, Ordering::Relaxed);
            let temporary = target.with_file_name(format!(
                ".{}.tmp-{}-{number}",
                target.file_name().map(|name| name.to_string_lossy().into_owned()).unwrap_or_default(),
                std::process::id()
            ));
            let mut file = fs::OpenOptions::new().write(true).create_new(true).open(&temporary).map_err(io(path))?;
            staged.push((temporary.clone(), target.clone()));
            file.write_all(files[*path].as_bytes()).map_err(io(path))?;
            file.sync_all().map_err(io(path))?;
        }
        Ok(())
    };
    if let Err(error) = stage() {
        for (temporary, _) in &staged {
            let _ = fs::remove_file(temporary);
        }
        return Err(error);
    }
    for (temporary, target) in &staged {
        if let Err(source) = fs::rename(temporary, target) {
            for (left, _) in &staged {
                let _ = fs::remove_file(left);
            }
            return Err(FolderError::Io { path: target.display().to_string(), source });
        }
    }
    for removal in removals {
        if fs::symlink_metadata(&removal).is_ok_and(|metadata| metadata.is_file()) {
            let _ = fs::remove_file(&removal);
            remove_empty_folders(&root, removal.parent());
        }
    }
    Ok(())
}

/// Makes `folder` and its parents below `root`, one at a time, refusing a link.
fn make_folders(root: &Path, folder: &Path, path: &str) -> Result<(), FolderError> {
    let relative = folder.strip_prefix(root).map_err(|_| FolderError::Link(path.to_owned()))?;
    let mut current = root.to_path_buf();
    for part in relative.components() {
        current.push(part);
        match fs::symlink_metadata(&current) {
            Ok(metadata) if metadata.file_type().is_symlink() => return Err(FolderError::Link(path.to_owned())),
            Ok(metadata) if metadata.is_dir() => {}
            Ok(_) => return Err(FolderError::NotAFile(path.to_owned())),
            Err(_) => fs::create_dir(&current).map_err(io(path))?,
        }
    }
    Ok(())
}

/// Removes the empty folders above a removed file, up to (not including) `root`.
fn remove_empty_folders(root: &Path, mut folder: Option<&Path>) {
    while let Some(current) = folder {
        if current == root || !current.starts_with(root) || fs::remove_dir(current).is_err() {
            return;
        }
        folder = current.parent();
    }
}
