//! Unpacking a project zip safely, for Import in Graphrt Studio (an uploaded zip, or the zip
//! GitHub makes of a repository): the person has no folder the server can read, so the
//! project arrives as an archive and is unpacked into a new folder of the team's workspace.
//!
//! Nothing in the archive runs, and nothing leaves the new folder:
//!
//! - every entry name is checked before anything is written: no absolute path, drive letter,
//!   `..`, or NUL; a name with `\` is read as a Windows path;
//! - links (and device files) are left out, uploaded or downloaded alike: nothing is made from
//!   them and nothing follows them, so no file can point outside the folder;
//! - files are created new (never over another file), without the permissions the archive
//!   asks for (nothing becomes executable);
//! - limits: size of the archive, number of files, size of one file and of everything
//!   unpacked (counted while writing, not taken from the sizes the archive declares, so an
//!   archive that lies about its sizes stops too);
//! - `__MACOSX/`, `.DS_Store` and `.git/` are left out.
//!
//! A refused archive leaves nothing behind: the caller removes the folder it gave.

use std::fs::{File, OpenOptions};
use std::io::{Read, Seek};
use std::path::{Path, PathBuf};

use super::github::CloneFailure;

/// The largest archive taken (compressed): the upload limit of the Studio server.
pub const MAX_ARCHIVE_BYTES: u64 = 100 * 1024 * 1024;
/// Everything unpacked together.
pub const MAX_UNPACKED_BYTES: u64 = 300 * 1024 * 1024;
/// One file.
pub const MAX_FILE_BYTES: u64 = 100 * 1024 * 1024;
/// Files and folders in the archive.
pub const MAX_ENTRIES: usize = 10_000;
/// Folders deep.
const MAX_DEPTH: usize = 32;

/// Unpacks the zip at `archive` into `target` (made here, must not exist yet).
///
/// # Errors
/// [`CloneFailure::ArchiveInvalid`] for something that is not a readable zip,
/// [`CloneFailure::ArchiveUnsafe`] for a name that leaves the folder or a link,
/// [`CloneFailure::ArchiveTooLarge`] over a limit.
pub fn unpack_file(archive: &Path, target: &Path) -> Result<(), CloneFailure> {
    let file = File::open(archive).map_err(|error| {
        log::info!("project zip: cannot open {}: {error}", archive.display());
        CloneFailure::ArchiveInvalid
    })?;
    let size = file.metadata().map_err(|_| CloneFailure::ArchiveInvalid)?.len();
    if size > MAX_ARCHIVE_BYTES {
        return Err(CloneFailure::ArchiveTooLarge);
    }
    unpack(file, target)
}

/// Unpacks a zip read from `reader` into `target`; see [`unpack_file`].
pub fn unpack<R: Read + Seek>(reader: R, target: &Path) -> Result<(), CloneFailure> {
    let mut zip = zip::ZipArchive::new(reader).map_err(|error| {
        log::info!("project zip: not a zip: {error}");
        CloneFailure::ArchiveInvalid
    })?;
    if zip.len() > MAX_ENTRIES {
        return Err(CloneFailure::ArchiveTooLarge);
    }
    let plan = plan_entries(&mut zip)?;
    std::fs::create_dir_all(target).map_err(|error| {
        log::warn!("project zip: cannot make {}: {error}", target.display());
        CloneFailure::Other
    })?;
    let mut written_total: u64 = 0;
    for (index, relative) in plan {
        let destination = relative.iter().fold(target.to_path_buf(), |path, part| path.join(part));
        let mut entry = zip.by_index(index).map_err(|_| CloneFailure::ArchiveInvalid)?;
        if entry.is_dir() {
            std::fs::create_dir_all(&destination).map_err(|_| CloneFailure::ArchiveInvalid)?;
            continue;
        }
        if let Some(parent) = destination.parent() {
            std::fs::create_dir_all(parent).map_err(|_| CloneFailure::ArchiveInvalid)?;
        }
        // `create_new`: a name repeated in the archive, or a case-only twin on a computer that
        // ignores case, is refused instead of written over the first.
        let mut output = OpenOptions::new().write(true).create_new(true).open(&destination).map_err(|error| {
            log::info!("project zip: cannot create {}: {error}", destination.display());
            CloneFailure::ArchiveInvalid
        })?;
        let allowed = MAX_FILE_BYTES.min(MAX_UNPACKED_BYTES - written_total);
        let copied = std::io::copy(&mut (&mut entry).take(allowed + 1), &mut output).map_err(|error| {
            log::info!("project zip: cannot read {}: {error}", destination.display());
            CloneFailure::ArchiveInvalid
        })?;
        if copied > allowed {
            return Err(CloneFailure::ArchiveTooLarge);
        }
        written_total += copied;
    }
    Ok(())
}

/// Looks at every entry before anything is written: the entries to write (index and the clean
/// relative path), or why the archive is refused.
fn plan_entries<R: Read + Seek>(zip: &mut zip::ZipArchive<R>) -> Result<Vec<(usize, Vec<String>)>, CloneFailure> {
    let mut plan = Vec::new();
    let mut declared_total: u64 = 0;
    for index in 0..zip.len() {
        let entry = zip.by_index_raw(index).map_err(|_| CloneFailure::ArchiveInvalid)?;
        let name = entry.name().map_err(|_| CloneFailure::ArchiveUnsafe)?;
        if entry.is_symlink() || !is_plain_kind(entry.unix_mode()) {
            // Left out, never made and never followed: real repositories hold a few links (a
            // shared header, a `latest` folder) that have nothing to do with the project, and
            // one of them must not stop the whole import. A later entry below the link's name
            // becomes a plain folder of the copy, inside it like every other file.
            log::info!("project zip: left out the link or special file {name}");
            continue;
        }
        let Some(relative) = clean_entry_name(&name)? else { continue };
        declared_total = declared_total.saturating_add(entry.size());
        if entry.size() > MAX_FILE_BYTES || declared_total > MAX_UNPACKED_BYTES {
            return Err(CloneFailure::ArchiveTooLarge);
        }
        plan.push((index, relative));
    }
    Ok(plan)
}

/// A regular file or a folder (no unix mode: made on Windows, plain).
fn is_plain_kind(mode: Option<u32>) -> bool {
    const KIND_MASK: u32 = 0o170_000;
    const REGULAR: u32 = 0o100_000;
    const FOLDER: u32 = 0o040_000;
    mode.is_none_or(|mode| matches!(mode & KIND_MASK, 0 | REGULAR | FOLDER))
}

/// The entry name as plain parts, `None` for what is left out.
///
/// # Errors
/// [`CloneFailure::ArchiveUnsafe`] for a name that is absolute, has a drive, a `..` part or a
/// NUL, or goes deeper than [`MAX_DEPTH`].
fn clean_entry_name(name: &str) -> Result<Option<Vec<String>>, CloneFailure> {
    if name.contains('\0') {
        return Err(CloneFailure::ArchiveUnsafe);
    }
    let slashed = name.replace('\\', "/");
    if slashed.starts_with('/') {
        return Err(CloneFailure::ArchiveUnsafe);
    }
    let mut parts: Vec<String> = Vec::new();
    for part in slashed.split('/') {
        match part {
            "" | "." => {}
            ".." => return Err(CloneFailure::ArchiveUnsafe),
            part if part.contains(':') => return Err(CloneFailure::ArchiveUnsafe),
            part => parts.push(part.to_owned()),
        }
    }
    if parts.is_empty() || parts.len() > MAX_DEPTH {
        return if parts.is_empty() { Ok(None) } else { Err(CloneFailure::ArchiveTooLarge) };
    }
    let skipped = parts.iter().any(|part| part == "__MACOSX" || part == ".git")
        || parts.last().is_some_and(|last| last == ".DS_Store");
    Ok((!skipped).then_some(parts))
}

/// The folder an unpacked archive's project is in: the one folder everything was zipped
/// inside (GitHub's `repo-branch/`, a zipped project folder), else the unpacked folder itself.
pub fn content_root(unpacked: &Path) -> PathBuf {
    let mut entries = match std::fs::read_dir(unpacked) {
        Ok(entries) => entries.filter_map(Result::ok),
        Err(_) => return unpacked.to_path_buf(),
    };
    match (entries.next(), entries.next()) {
        (Some(only), None) if only.file_type().is_ok_and(|kind| kind.is_dir()) => only.path(),
        _ => unpacked.to_path_buf(),
    }
}

#[cfg(test)]
#[path = "archive_tests.rs"]
mod tests;
