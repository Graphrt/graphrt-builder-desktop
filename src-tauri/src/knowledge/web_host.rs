//! What a web host (Graphrt Studio) sets once at start so knowledge bases fit a server shared by
//! a team. The desktop app sets none of it and keeps its own behavior:
//!
//! - the largest file one source reads ([`set_max_file_bytes`], 50 MB by default);
//! - the folder holding files the host stored for the team (uploads): removing a source or a
//!   knowledge base deletes the files it owned ([`set_managed_files_root`]);
//! - a guard consulted before knowledge grows, so a team over its disk ceiling is told so
//!   instead of filling the volume ([`set_space_guard`]);
//! - the OAuth apps of the host and the address the browser comes back to
//!   ([`set_oauth_clients`], [`set_oauth_redirect_uri`]).

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, OnceLock, RwLock};

use super::connectors::OAuthProvider;
use super::sources::MAX_FILE_BYTES;
use crate::error::{AppError, AppResult};

static MAX_FILE: AtomicU64 = AtomicU64::new(MAX_FILE_BYTES);

/// Lets sources read files up to `bytes` (the desktop app keeps [`MAX_FILE_BYTES`]).
pub fn set_max_file_bytes(bytes: u64) {
    MAX_FILE.store(bytes.max(1), Ordering::Relaxed);
}

/// The largest file a source reads.
pub fn max_file_bytes() -> u64 {
    MAX_FILE.load(Ordering::Relaxed)
}

static MANAGED_ROOT: OnceLock<PathBuf> = OnceLock::new();

/// Files under `root` belong to the host: deleting their source deletes them. Set once.
pub fn set_managed_files_root(root: PathBuf) {
    let _already_set = MANAGED_ROOT.set(root);
}

/// The folder to delete when a source whose files are at `location` goes away: the upload
/// folder `<root>/<person>/uploads/<id>` that holds `location`, never anything outside it.
pub fn upload_folder_of(root: &Path, location: &Path) -> Option<PathBuf> {
    let relative = location.strip_prefix(root).ok()?;
    let mut parts = relative.components();
    let person = parts.next()?;
    let uploads = parts.next()?;
    let id = parts.next()?;
    let plain = |part: std::path::Component<'_>| matches!(part, std::path::Component::Normal(_));
    if !(plain(person) && plain(id)) || uploads.as_os_str() != "uploads" {
        return None;
    }
    Some(root.join(person.as_os_str()).join("uploads").join(id.as_os_str()))
}

/// Deletes the files the host stored for a source that is gone (best effort, logged).
pub(super) fn delete_managed_files(location: &str) {
    if let Some(root) = MANAGED_ROOT.get() {
        delete_files_under(root, location);
    }
}

fn delete_files_under(root: &Path, location: &str) {
    let Some(folder) = upload_folder_of(root, Path::new(location)) else { return };
    if let Err(error) = std::fs::remove_dir_all(&folder) {
        if error.kind() != std::io::ErrorKind::NotFound {
            log::warn!("could not delete the uploaded files of a knowledge source: {error}");
        }
    }
}

/// Answers whether knowledge may grow; the message is shown to the person.
pub type SpaceGuard = Arc<dyn Fn() -> Result<(), String> + Send + Sync>;

static SPACE_GUARD: RwLock<Option<SpaceGuard>> = RwLock::new(None);

/// Sets the guard (the host's disk ceiling for the team's knowledge).
pub fn set_space_guard(guard: SpaceGuard) {
    if let Ok(mut slot) = SPACE_GUARD.write() {
        *slot = Some(guard);
    }
}

/// # Errors
/// `InvalidInput` with the guard's message when the team is over its ceiling.
pub fn check_space() -> AppResult<()> {
    run_guard(SPACE_GUARD.read().ok().and_then(|slot| slot.clone()).as_ref())
}

fn run_guard(guard: Option<&SpaceGuard>) -> AppResult<()> {
    match guard {
        Some(guard) => guard().map_err(AppError::InvalidInput),
        None => Ok(()),
    }
}

/// The OAuth apps a web host signs in with (the build's own are for the desktop app).
#[derive(Debug, Clone, Default)]
pub struct OAuthClients {
    pub google_client_id: Option<String>,
    pub google_client_secret: Option<String>,
    pub microsoft_client_id: Option<String>,
}

static OAUTH_CLIENTS: RwLock<Option<OAuthClients>> = RwLock::new(None);

pub fn set_oauth_clients(clients: OAuthClients) {
    if let Ok(mut slot) = OAUTH_CLIENTS.write() {
        *slot = Some(clients);
    }
}

/// The host's client id and secret for `provider`, when it has set them.
pub(super) fn host_client(provider: OAuthProvider) -> Option<(String, Option<String>)> {
    let clients = OAUTH_CLIENTS.read().ok()?.clone()?;
    let (id, secret) = match provider {
        OAuthProvider::Google => (clients.google_client_id, clients.google_client_secret),
        OAuthProvider::Microsoft => (clients.microsoft_client_id, None),
    };
    id.map(|id| id.trim().to_owned()).filter(|id| !id.is_empty()).map(|id| (id, secret.filter(|s| !s.is_empty())))
}

static REDIRECT_URI: OnceLock<String> = OnceLock::new();

/// The address the browser returns to after signing in to a service (this server's own).
pub fn set_oauth_redirect_uri(uri: String) {
    let _already_set = REDIRECT_URI.set(uri);
}

pub(super) fn oauth_redirect_uri() -> Option<&'static str> {
    REDIRECT_URI.get().map(String::as_str)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn removing_a_source_deletes_its_upload_folder_and_nothing_else() {
        let data = tempfile::tempdir().unwrap();
        let root = data.path().join("studio-files");
        let upload = root.join("acc_1/uploads/u1");
        std::fs::create_dir_all(upload.join("Handbook")).unwrap();
        std::fs::write(upload.join("Handbook/a.md"), "a").unwrap();
        let other = root.join("acc_1/uploads/u2");
        std::fs::create_dir_all(&other).unwrap();
        std::fs::write(other.join("b.md"), "b").unwrap();
        let outside = data.path().join("report.pdf");
        std::fs::write(&outside, "x").unwrap();
        delete_files_under(&root, upload.join("Handbook").to_str().unwrap());
        assert!(!upload.exists() && other.join("b.md").exists());
        delete_files_under(&root, outside.to_str().unwrap());
        delete_files_under(&root, root.to_str().unwrap());
        assert!(outside.exists() && root.join("acc_1").exists(), "files that are not the host's are never touched");
        // Already gone is fine.
        delete_files_under(&root, upload.to_str().unwrap());
    }

    #[test]
    fn a_full_team_gets_the_guard_message_and_no_guard_means_no_limit() {
        assert!(run_guard(None).is_ok());
        let open: SpaceGuard = Arc::new(|| Ok(()));
        let full: SpaceGuard = Arc::new(|| Err("The team's knowledge space is full".to_owned()));
        assert!(run_guard(Some(&open)).is_ok());
        let error = run_guard(Some(&full)).unwrap_err();
        assert!(matches!(error, AppError::InvalidInput(ref message) if message.contains("is full")), "{error:?}");
        assert!(check_space().is_ok(), "the tests of this crate set no guard");
    }

    #[test]
    fn only_the_upload_folder_of_a_person_is_deleted() {
        let root = Path::new("/data/studio-files");
        let folder = Path::new("/data/studio-files/acc_1/uploads/u1");
        assert_eq!(upload_folder_of(root, &folder.join("report.pdf")).as_deref(), Some(folder));
        assert_eq!(upload_folder_of(root, &folder.join("Handbook/a.md")).as_deref(), Some(folder));
        assert_eq!(upload_folder_of(root, folder).as_deref(), Some(folder));
        for outside in [
            "/data/studio-files",
            "/data/studio-files/acc_1",
            "/data/studio-files/acc_1/uploads",
            "/data/studio-files/acc_1/downloads/u1/a.pdf",
            "/data/projects/uploaded/x",
            "/home/me/report.pdf",
            "/data/studio-files/../graphrt.db",
        ] {
            assert_eq!(upload_folder_of(root, Path::new(outside)), None, "{outside}");
        }
    }
}
